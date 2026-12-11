use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MoaPhase {
    Idle,
    Staging,
    NextTurn,
    Session,
    Engaged,
}

impl MoaPhase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Staging => "staging",
            Self::NextTurn => "next-turn",
            Self::Session => "session",
            Self::Engaged => "engaged",
        }
    }

    pub(crate) fn is_live(self) -> bool {
        !matches!(self, Self::Idle | Self::Staging)
    }
}

impl App {
    pub(crate) fn moa_phase(&self) -> MoaPhase {
        if self.moa_one_shot.is_some() {
            MoaPhase::NextTurn
        } else if self.moa_restore_after_turn {
            MoaPhase::Engaged
        } else if self.moa_session.is_some() {
            MoaPhase::Session
        } else if self.moa_deck.is_some() {
            MoaPhase::Staging
        } else {
            MoaPhase::Idle
        }
    }

    pub(crate) fn moa_armed(&self) -> Option<&crate::agent::formations::MoaEngagement> {
        self.moa_one_shot.as_ref().or(self.moa_session.as_ref())
    }

    pub(crate) fn close_moa_deck(&mut self) {
        self.moa_deck = None;
        self.scryglass
            .controller
            .leave_route(crate::ui::scryglass::StageRoute::Formation);
    }

    pub(crate) fn open_moa_deck(&mut self, arg: Option<&str>) {
        self.launch_interaction();
        match arg.map(str::trim).filter(|s| !s.is_empty()) {
            Some(a) if a.eq_ignore_ascii_case("clear") || a.eq_ignore_ascii_case("off") => {
                self.clear_moa_arm();
                self.system_msg(
                    "Formation cleared — normal coordinator turns restored".to_string(),
                );
            }
            Some(a) if a.eq_ignore_ascii_case("ledger") || a.eq_ignore_ascii_case("report") => {
                self.system_msg(crate::agent::swarm::ledger::report_text(
                    None,
                    self.tools.current_workspace(),
                ));
            }
            Some(a) if a.eq_ignore_ascii_case("status") => {
                self.system_msg(self.moa_card_status_text());
            }
            Some(a) if crate::agent::formations::formation_alias(a).is_some() => {
                let id = crate::agent::formations::formation_alias(a).expect("checked above");
                self.open_moa_deck(None);
                self.select_moa_card(id);
                self.system_msg(format!(
                    "{} roster loaded — inspect or change each graph seat, then engage next turn or session",
                    crate::agent::formations::formation(id).name
                ));
            }
            _ => {
                self.agent_menu = None;
                self.scryglass
                    .navigate(crate::ui::scryglass::StageRoute::Formation);
                if self.moa_deck.is_none() {
                    let mut deck =
                        crate::agent::formations::MoaDeckState::new(self.bag.moa_model_choices());
                    if let Some(active) = self.moa_armed() {
                        deck.load_engagement(active);
                    }
                    self.moa_deck = Some(deck);
                }
                let _ = self
                    .module_host
                    .activate(&crate::platform::runtime::ModuleId::new("artifacts"));
                let live = if self.flight_owner().is_agent_busy() {
                    " · current run keeps its existing roster"
                } else {
                    ""
                };
                self.system_msg(format!(
                    "Formation roster open — Up/Down formation, Enter/N arm next turn, S session, Tab slots, T think{live}"
                ));
            }
        }
    }

    pub(crate) fn moa_deck_owns_input(&self) -> bool {
        self.moa_deck.is_some()
            && !self.shell_focused
            && self
                .module_host
                .focused()
                .is_some_and(|id| id.as_str() == "artifacts")
    }

    pub(crate) fn moa_deck_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        if !self.moa_deck_owns_input() {
            return false;
        }
        let Some(deck) = self.moa_deck.as_mut() else {
            return false;
        };
        if matches!(code, KeyCode::Esc) && (self.thinking.is_some() || self.bg_job.is_some()) {
            return false;
        }
        if modifiers.contains(KeyModifiers::CONTROL) && matches!(code, KeyCode::Char('c' | 'g')) {
            return false;
        }
        if modifiers != KeyModifiers::NONE {
            return true;
        }
        if deck.focus() == crate::agent::formations::MoaDeckFocus::Models {
            return match code {
                KeyCode::Esc => {
                    deck.close_model_picker();
                    true
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    deck.move_model(-1);
                    true
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    deck.move_model(1);
                    true
                }
                KeyCode::Enter => {
                    deck.assign_selected_model();
                    true
                }
                _ => matches!(code, KeyCode::Char(_)),
            };
        }
        if deck.focus() == crate::agent::formations::MoaDeckFocus::Efforts {
            return match code {
                KeyCode::Esc => {
                    deck.close_effort_picker();
                    true
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    deck.move_effort(-1);
                    true
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    deck.move_effort(1);
                    true
                }
                KeyCode::Enter => {
                    self.stage_moa_effort_selected();
                    true
                }
                _ => matches!(code, KeyCode::Char(_)),
            };
        }
        match code {
            KeyCode::Esc => {
                self.close_moa_deck();
                true
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if deck.focus() == crate::agent::formations::MoaDeckFocus::Slots {
                    deck.move_slot(-1);
                } else {
                    deck.move_selection(-1);
                }
                true
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if deck.focus() == crate::agent::formations::MoaDeckFocus::Slots {
                    deck.move_slot(1);
                } else {
                    deck.move_selection(1);
                }
                true
            }
            KeyCode::Left | KeyCode::BackTab => {
                deck.focus_formations();
                true
            }
            KeyCode::Right | KeyCode::Tab => {
                deck.focus_slots();
                true
            }
            KeyCode::Enter => {
                if deck.focus() == crate::agent::formations::MoaDeckFocus::Formations {
                    self.play_selected_moa_card(false);
                } else {
                    deck.open_model_picker();
                }
                true
            }
            KeyCode::Char('m') => {
                deck.open_model_picker();
                true
            }
            KeyCode::Char('t') => {
                self.open_moa_effort_picker();
                true
            }
            KeyCode::Char('n') | KeyCode::Char(' ') => {
                self.play_selected_moa_card(false);
                true
            }
            KeyCode::Char('s') | KeyCode::Char('a') => {
                self.play_selected_moa_card(true);
                true
            }
            KeyCode::Char('c') => {
                self.clear_moa_arm();
                self.system_msg(
                    "Formation cleared — normal coordinator turns restored".to_string(),
                );
                true
            }
            _ => matches!(code, KeyCode::Char(_)),
        }
    }

    pub(crate) fn moa_arm_chip(&self) -> Option<String> {
        let scope = match self.moa_phase() {
            MoaPhase::Idle | MoaPhase::Staging => return None,
            MoaPhase::Engaged => return Some(" · formation engaged ".to_string()),
            MoaPhase::NextTurn => "armed",
            MoaPhase::Session => "session",
        };
        let engagement = self.moa_armed()?;
        let formation = crate::agent::formations::formation(engagement.formation);
        Some(format!(
            " · {} {}/{} {scope} ",
            formation.name,
            engagement.roster.assigned_count(),
            engagement.roster.slot_count()
        ))
    }

    pub(crate) fn moa_arm_status(&self) -> String {
        if self.moa_phase() == MoaPhase::Engaged {
            return match &self.moa_session {
                Some(session) => format!(
                    "engaged · this turn · {} session",
                    crate::agent::formations::formation(session.formation).name
                ),
                None => "engaged · this turn".to_string(),
            };
        }
        match (&self.moa_one_shot, &self.moa_session) {
            (Some(next), Some(session)) => format!(
                "{} next · {} session",
                crate::agent::formations::formation(next.formation).name,
                crate::agent::formations::formation(session.formation).name
            ),
            (Some(next), None) => {
                format!(
                    "{} · next",
                    crate::agent::formations::formation(next.formation).name
                )
            }
            (None, Some(session)) => {
                format!(
                    "{} · session",
                    crate::agent::formations::formation(session.formation).name
                )
            }
            (None, None) => {
                if let Some(deck) = self.moa_deck.as_ref() {
                    let formation = deck.selected();
                    if formation.is_resting() {
                        "Solo · normal turns".to_string()
                    } else if !deck.selected_roster().is_ready() {
                        format!(
                            "{} · needs {}",
                            formation.name,
                            deck.selected_roster().missing_labels().join(",")
                        )
                    } else if !deck.selected_roster_online() {
                        format!("{} · route offline", formation.name)
                    } else {
                        format!("{} · draft · Enter arms", formation.name)
                    }
                } else {
                    "Solo · normal turns".to_string()
                }
            }
        }
    }

    pub(crate) fn moa_formation_chip_label(&self) -> String {
        let scope = match self.moa_phase() {
            MoaPhase::Engaged => return "FORMATION/live".to_string(),
            MoaPhase::NextTurn => Some("next"),
            MoaPhase::Session => Some("sess"),
            MoaPhase::Staging | MoaPhase::Idle => None,
        };
        if let (Some(scope), Some(engagement)) = (scope, self.moa_armed()) {
            let name = crate::agent::formations::formation(engagement.formation).name;
            return format!("{name}/{scope}");
        }
        if let Some(deck) = self.moa_deck.as_ref() {
            let formation = deck.selected();
            if !formation.is_resting() {
                return format!("{}/draft", formation.name);
            }
        }
        "FORMATION".to_string()
    }

    pub(crate) fn select_moa_card(&mut self, id: crate::agent::formations::FormationId) {
        if let Some(deck) = self.moa_deck.as_mut() {
            deck.select(id);
        }
    }

    pub(crate) fn select_or_arm_moa_card(&mut self, id: crate::agent::formations::FormationId) {
        let already_selected = self
            .moa_deck
            .as_ref()
            .is_some_and(|deck| deck.selected().id == id);
        self.select_moa_card(id);
        if !already_selected {
            return;
        }
        let ready = self.moa_deck.as_ref().is_some_and(|deck| {
            !deck.selected().is_resting()
                && deck.selected_roster().is_ready()
                && deck.selected_roster_online()
        });
        if ready {
            self.play_selected_moa_card(false);
        }
    }

    pub(crate) fn select_moa_slot(&mut self, index: usize) {
        if let Some(deck) = self.moa_deck.as_mut()
            && deck.select_slot(index)
        {
            deck.open_model_picker();
        }
    }

    pub(crate) fn assign_moa_model(&mut self, index: usize) {
        if let Some(deck) = self.moa_deck.as_mut() {
            deck.assign_model(index);
        }
    }

    pub(crate) fn open_moa_effort_picker(&mut self) {
        self.launch_interaction();
        let Some(deck) = self.moa_deck.as_ref() else {
            return;
        };
        let slots = deck.selected().slots();
        if slots.is_empty() {
            self.system_msg(
                "Solo Strike has no formation seats — the coordinator keeps its own THINK setting"
                    .to_string(),
            );
            return;
        }
        let slot_index = deck.selected_slot_index();
        let Some(slot) = slots.get(slot_index) else {
            return;
        };
        if slot.role == crate::agent::formations::FormationRole::Scout {
            self.system_msg(format!(
                "{}: effort n/a — the swarm carries no scout seat effort; the scout rides its route's own THINK",
                slot.label()
            ));
            return;
        }
        let Some(route) = deck.selected_roster().assignment(slot_index) else {
            self.system_msg(format!(
                "{} has no model — assign one (Enter/M) before staging THINK effort",
                slot.label()
            ));
            return;
        };
        let (agent_index, route_slot_index) = (route.agent_index, route.slot_index);
        let levels = self
            .bag
            .route_choices()
            .iter()
            .find(|choice| {
                choice.agent_index == agent_index && choice.slot_index == route_slot_index
            })
            .map(|choice| choice.reasoning_levels.to_vec())
            .unwrap_or_default();
        if let Some(deck) = self.moa_deck.as_mut() {
            deck.open_effort_picker(levels);
        }
    }

    pub(crate) fn stage_moa_effort(&mut self, index: usize) {
        let Some(deck) = self.moa_deck.as_mut() else {
            return;
        };
        let Some((role, staged)) = deck.stage_effort(index) else {
            return;
        };
        match staged {
            Some(effort) => self.system_msg(format!(
                "{} seats staged at THINK {effort} — rides each seat call when this roster engages",
                role.label()
            )),
            None => self.system_msg(format!(
                "{} seats cleared — back to the env seat effort policy",
                role.label()
            )),
        }
    }

    pub(crate) fn stage_moa_effort_selected(&mut self) {
        let Some(index) = self
            .moa_deck
            .as_ref()
            .map(|deck| deck.selected_effort_index())
        else {
            return;
        };
        self.stage_moa_effort(index);
    }

    pub(crate) fn play_selected_moa_card(&mut self, session: bool) {
        let Some(deck) = self.moa_deck.as_ref() else {
            return;
        };
        let unavailable = deck.unavailable_slot_labels();
        let engagement = deck.engagement();
        if !unavailable.is_empty() {
            self.system_msg(format!(
                "Formation roster has offline or changed route(s) at {} — choose replacements before engaging",
                unavailable.join(", ")
            ));
            return;
        }
        let Some(engagement) = engagement else {
            return;
        };
        self.arm_moa_engagement(engagement, session);
    }

    pub(crate) fn clear_moa_cards(&mut self) {
        self.clear_moa_arm();
        self.system_msg("Formation cleared — normal coordinator turns restored".to_string());
    }

    /// Active quick-formation preset shown in the Concept I2 popover.
    pub(crate) fn active_quick_formation(&self) -> crate::agent::formations::FormationId {
        use crate::agent::formations::FormationId;
        match self.moa_armed().map(|e| e.formation) {
            None | Some(FormationId::SoloStrike) => FormationId::SoloStrike,
            Some(FormationId::Council) => FormationId::Council,
            Some(_) => FormationId::AllIn,
        }
    }

    /// Immediately apply a Solo / Council / Swarm formation preset from the
    /// Concept I2 Model dropdown without opening the full roster board.
    pub(crate) fn select_quick_formation(&mut self, id: crate::agent::formations::FormationId) {
        use crate::agent::formations::{FormationId, FormationRoster, MoaEngagement};
        crate::ui::behavior_state::note_panel_pulse(
            crate::ui::behavior_state::PanelPulseRoute::FantasiaStem { lane: 3 },
        );
        if id == FormationId::SoloStrike {
            self.clear_moa_arm();
            return;
        }
        let choices = self.bag.moa_model_choices();
        let roster = FormationRoster::new(id, &choices);
        if let Some(engagement) = MoaEngagement::new(id, roster)
            && engagement.roster.is_ready()
        {
            self.arm_moa_engagement(engagement, true);
        } else {
            self.open_moa_deck(None);
            self.select_moa_card(id);
        }
    }

    pub(crate) fn apply_armed_moa_to_turn(&mut self) -> bool {
        let one_shot = self.moa_one_shot.clone();
        let Some(engagement) = one_shot.clone().or_else(|| self.moa_session.clone()) else {
            return true;
        };
        let formation = *crate::agent::formations::formation(engagement.formation);
        if formation.is_resting() {
            return true;
        }
        if self.moa_restore_route.is_none() {
            self.moa_restore_route = Some(self.bag.selected_route_indices());
        }
        formation.apply_sota_env();
        match self.bag.activate_sota_moa_with_roster(&engagement.roster) {
            Ok(_) => {
                if one_shot.is_some() {
                    self.moa_one_shot = None;
                    self.moa_restore_after_turn = true;
                }
                true
            }
            Err(e) => {
                if one_shot.is_some() {
                    if let Some(session) = self.moa_session.as_ref() {
                        crate::agent::formations::formation(session.formation).apply_sota_env();
                    } else {
                        crate::agent::formations::formation(
                            crate::agent::formations::FormationId::SoloStrike,
                        )
                        .apply_sota_env();
                    }
                } else {
                    crate::agent::formations::formation(
                        crate::agent::formations::FormationId::SoloStrike,
                    )
                    .apply_sota_env();
                }
                self.system_msg(format!(
                    "Formation could not engage: {e} — draft kept for repair; no turn was sent"
                ));
                self.open_moa_deck(None);
                false
            }
        }
    }

    pub(crate) fn restore_moa_after_turn(&mut self) {
        if !std::mem::take(&mut self.moa_restore_after_turn) {
            return;
        }
        if let Some(session) = self.moa_session.clone() {
            crate::agent::formations::formation(session.formation).apply_sota_env();
            match self.bag.activate_sota_moa_with_roster(&session.roster) {
                Ok(_) => return,
                Err(error) => self.system_msg(format!(
                    "Session formation could not resume: {error} — restored the prior route"
                )),
            }
        }
        crate::agent::formations::formation(crate::agent::formations::FormationId::SoloStrike)
            .apply_sota_env();
        if let Some((agent_index, slot_index)) = self.moa_restore_route.take()
            && !self.bag.restore_route(agent_index, slot_index)
        {
            self.bag.settle_in_hand();
        }
    }

    fn arm_moa_engagement(
        &mut self,
        engagement: crate::agent::formations::MoaEngagement,
        session: bool,
    ) {
        let formation = *crate::agent::formations::formation(engagement.formation);
        if formation.is_resting() {
            self.clear_moa_arm();
            self.close_moa_deck();
            self.system_msg("Solo Strike selected — normal coordinator turns restored".to_string());
            return;
        }
        if !engagement.roster.is_ready() {
            self.system_msg(format!(
                "Formation roster incomplete — assign model(s) to {} before engaging",
                engagement.roster.missing_labels().join(", ")
            ));
            return;
        }
        if session {
            self.moa_session = Some(engagement.clone());
            self.moa_one_shot = None;
        } else {
            self.moa_one_shot = Some(engagement.clone());
        }
        self.close_moa_deck();
        let scope = if session {
            "armed for session"
        } else {
            "armed for one turn"
        };
        let live = if self.flight_owner().is_agent_busy() {
            " · current run unchanged"
        } else {
            ""
        };
        let efforts = engagement.roster.seat_efforts();
        let staged = [
            (
                crate::agent::formations::FormationRole::Propose,
                &efforts.propose,
            ),
            (
                crate::agent::formations::FormationRole::Judge,
                &efforts.judge,
            ),
            (
                crate::agent::formations::FormationRole::Verify,
                &efforts.verify,
            ),
            (
                crate::agent::formations::FormationRole::Aggregate,
                &efforts.aggregate,
            ),
        ]
        .into_iter()
        .filter_map(|(role, effort)| {
            effort
                .as_deref()
                .map(|effort| format!("{} {effort}", role.label()))
        })
        .collect::<Vec<_>>();
        let think = if staged.is_empty() {
            String::new()
        } else {
            format!(" · THINK {}", staged.join(" / "))
        };
        self.system_msg(format!(
            "{} {scope} — {} roster seats ({} metered/remote · {} local), adaptive input spend · provider-native generation · final output shaped, est {}{}{}",
            formation.name,
            engagement.roster.slot_count(),
            engagement.roster.metered_count(),
            engagement.roster.local_count(),
            formation.est_cost_label(),
            think,
            live
        ));
    }

    pub(crate) fn clear_moa_arm(&mut self) {
        self.moa_one_shot = None;
        self.moa_session = None;
        if self.flight_owner().is_agent_busy() {
            self.moa_restore_after_turn |= self.moa_restore_route.is_some();
        } else {
            self.moa_restore_after_turn = false;
            crate::agent::formations::formation(crate::agent::formations::FormationId::SoloStrike)
                .apply_sota_env();
            if let Some((agent_index, slot_index)) = self.moa_restore_route.take()
                && !self.bag.restore_route(agent_index, slot_index)
            {
                self.bag.settle_in_hand();
            }
        }
    }

    fn moa_card_status_text(&self) -> String {
        let one = self
            .moa_one_shot
            .as_ref()
            .map(|engagement| crate::agent::formations::formation(engagement.formation).name)
            .unwrap_or("(none)");
        let session = self
            .moa_session
            .as_ref()
            .map(|engagement| crate::agent::formations::formation(engagement.formation).name)
            .unwrap_or("(none)");
        format!(
            "Agent formation\n  next turn {one}\n  session   {session}\n{}",
            self.bag.sota_moa_status()
        )
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/app_control__moa__tests.rs"]
mod tests;
