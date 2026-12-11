//! Borderless Frozen-Lake Etched-Circuit Orrery & live behavioral telemetry engine
//! for core `angelX` (no Delve).
//!
//! Consumes the exact `angel_plug::{feed::FeedWorld, stage::StageArt}` and
//! `angel_live::realm::RealmHost` streams, bridging live behavioral state into
//! `crate::ui::behavior_state` for the `angel-glass` GPU negative-z frozen-lake
//! backdrop (`z = -40..-10`) AND rendering high-craft `dotmax` 2×4 Braille parity
//! in plain terminals (`ANGEL_GLASS=0`).

use crate::agent::harness::{MomentumEngine, MomentumTier};
use crate::ui::behavior_state::{OrreryNode, RecentStep, StageTelemetry, note_stage_telemetry};
use crate::ui::hud::{HUD_BLUE, HUD_GOLD, HUD_PHOSPHOR, HUD_PURPLE, HUD_TEXT, HUD_VERIFIED};
use crate::ui::orrery::{chamfer_45, polyline_point_at};
use crate::ui::views::agent_view::{ComputerSubsystem, classify_computer_activity};
use angel_live::telemetry::{AtlasHealth, ClerkHealth, MemoryHealth, MotionMode};
use angel_plug::feed::{AgentKey, Evidence, Feed, Health, LoopFacts, LoopPhase, Serving};
use angel_plug::stage::StageFacts;
use dotmax::BrailleGrid;
use dotmax::primitives::draw_line_colored;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::Clear;
use std::collections::{HashSet, VecDeque};
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

const MAX_RECENT_STEPS: usize = 6;
const MAX_TRACKED_FILES: usize = 256;
const TRAVEL_TICKS: u8 = 6;
const BURST_TICKS: u8 = 16;
const STALL_WARN_SECS: u64 = 30;
const REPEAT_STUCK_THRESHOLD: u32 = 3;
const ERROR_STUCK_THRESHOLD: u32 = 2;

const ETCHED_DIM: Color = Color::Rgb(58, 78, 96);
const NODE_IDLE: Color = Color::Rgb(96, 118, 138);
const NODE_VISITED: Color = Color::Rgb(152, 178, 198);
const WARN_AMBER: Color = Color::Rgb(245, 166, 35);
const FAULT_RED: Color = Color::Rgb(235, 92, 86);
const COMPACT_VIOLET: Color = Color::Rgb(186, 132, 255);
const TELEMETRY_MUTED: Color = Color::Rgb(148, 166, 182);

/// Landmarks of the model's computer, aligned 1:1 with `ComputerSubsystem`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Station {
    #[default]
    Keep,
    Scriptorium,
    Smithy,
    Gatehouse,
    Observatory,
    RoundTable,
    Chapel,
}

impl Station {
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Keep => "Core",
            Self::Scriptorium => "READ",
            Self::Smithy => "BUILD",
            Self::Gatehouse => "NET",
            Self::Observatory => "READ",
            Self::RoundTable => "Core",
            Self::Chapel => "MEM",
        }
    }

    pub(crate) fn from_subsystem(sub: ComputerSubsystem) -> Self {
        match sub {
            ComputerSubsystem::Read => Self::Scriptorium,
            ComputerSubsystem::Build => Self::Smithy,
            ComputerSubsystem::Online => Self::Gatehouse,
            ComputerSubsystem::Vision => Self::Observatory,
            ComputerSubsystem::Council => Self::RoundTable,
            ComputerSubsystem::Memory => Self::Chapel,
        }
    }

    pub(crate) fn to_orrery_node(self, verb: &str, target: &str) -> OrreryNode {
        match self {
            Self::Keep | Self::RoundTable => OrreryNode::Core,
            Self::Scriptorium | Self::Observatory => OrreryNode::Read,
            Self::Smithy => {
                if OrreryNode::is_verify_activity(verb, target) {
                    OrreryNode::Verify
                } else {
                    OrreryNode::Build
                }
            }
            Self::Gatehouse => OrreryNode::Net,
            Self::Chapel => OrreryNode::Mem,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StuckReason {
    ConsecutiveErrors(u32),
    RepeatedCall(u32),
    LongWaitSecs(u64),
}

impl StuckReason {
    pub(crate) fn badge(&self) -> String {
        match self {
            Self::ConsecutiveErrors(n) => format!("STUCK? {n}x ERR"),
            Self::RepeatedCall(n) => format!("LOOPING x{n}"),
            Self::LongWaitSecs(s) => format!("WAIT {s}s"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VisualMood {
    Idle,
    Thinking,
    Working,
    Stuck(StuckReason),
    DoneOk,
    DoneFault,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveCall {
    pub(crate) id: String,
    pub(crate) station: Station,
    pub(crate) node: OrreryNode,
    pub(crate) verb: &'static str,
    pub(crate) target: String,
    pub(crate) started_at: Instant,
}

#[derive(Clone, Debug)]
pub(crate) struct ActivityStep {
    pub(crate) station: Station,
    pub(crate) node: OrreryNode,
    pub(crate) verb: &'static str,
    pub(crate) target: String,
    pub(crate) ok: bool,
}

/// Extensible session progression & telemetry counters.
#[derive(Clone, Debug, Default)]
pub(crate) struct StageProgress {
    pub(crate) station_visits: [u32; 7],
    pub(crate) node_visits: [u32; 6],
    pub(crate) turns_completed: u32,
    pub(crate) tools_ok: u32,
    pub(crate) tools_err: u32,
    pub(crate) compactions: u32,
    pub(crate) cache_tokens: u64,
    pub(crate) fresh_tokens: u64,
    pub(crate) evidence: Evidence,
}

impl StageProgress {
    pub(crate) fn cache_hit_pct(&self) -> Option<u8> {
        let total = self.cache_tokens.saturating_add(self.fresh_tokens);
        if total == 0 {
            return None;
        }
        Some(((self.cache_tokens.saturating_mul(100)) / total).min(100) as u8)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LoopSummary {
    pub(crate) active: bool,
    pub(crate) iteration: usize,
    pub(crate) phase: LoopPhase,
    pub(crate) promotions: usize,
}

impl Default for LoopSummary {
    fn default() -> Self {
        Self {
            active: false,
            iteration: 0,
            phase: LoopPhase::Idle,
            promotions: 0,
        }
    }
}

/// Lightweight, extensible visual feedback stage for core `angelX`.
pub(crate) struct MiniStage {
    ever_active: bool,
    turn_running: bool,
    lead_key: AgentKey,
    lead_label: String,
    seat_count: usize,
    station: Station,
    prev_station: Station,
    active_node: OrreryNode,
    prev_node: OrreryNode,
    travel_ticks_left: u8,
    active_call: Option<ActiveCall>,
    recent: VecDeque<ActivityStep>,
    touched_files: HashSet<String>,
    progress: StageProgress,
    consecutive_errors: u32,
    last_call_id: Option<String>,
    last_result_id: Option<String>,
    last_call_sig: Option<(Station, String)>,
    same_call_streak: u32,
    last_turn_ok: Option<bool>,
    compact_flash_ticks: u8,
    tick_counter: u64,
    memory_health: MemoryHealth,
    atlas_health: AtlasHealth,
    clerk_health: ClerkHealth,
    loop_info: LoopSummary,
    last_notice: Option<String>,
    momentum: MomentumEngine,
    burst_ticks_left: u8,
}

impl Default for MiniStage {
    fn default() -> Self {
        Self {
            ever_active: false,
            turn_running: false,
            lead_key: AgentKey::Unknown,
            lead_label: "angelX".to_string(),
            seat_count: 1,
            station: Station::Keep,
            prev_station: Station::Keep,
            active_node: OrreryNode::Core,
            prev_node: OrreryNode::Core,
            travel_ticks_left: 0,
            active_call: None,
            recent: VecDeque::with_capacity(MAX_RECENT_STEPS),
            touched_files: HashSet::new(),
            progress: StageProgress::default(),
            consecutive_errors: 0,
            last_call_id: None,
            last_result_id: None,
            last_call_sig: None,
            same_call_streak: 0,
            last_turn_ok: None,
            compact_flash_ticks: 0,
            tick_counter: 0,
            memory_health: MemoryHealth::Healthy,
            atlas_health: AtlasHealth::Healthy,
            clerk_health: ClerkHealth::Idle,
            loop_info: LoopSummary::default(),
            last_notice: None,
            momentum: MomentumEngine::new(),
            burst_ticks_left: 0,
        }
    }
}

impl MiniStage {
    /// Preserves cold-launch detection until work begins.
    pub(crate) fn is_idle_before_first_work(&self) -> bool {
        !self.ever_active && !self.turn_running && !self.loop_info.active
    }

    pub(crate) fn wants_fast_tick(&self) -> bool {
        self.turn_running
            || self.active_call.is_some()
            || self.travel_ticks_left > 0
            || self.compact_flash_ticks > 0
            || self.burst_ticks_left > 0
            || self.loop_info.active
    }

    pub(crate) fn memory_degraded(&self) -> bool {
        !matches!(self.memory_health, MemoryHealth::Healthy)
    }

    pub(crate) fn latest_work(&self) -> Option<(String, String)> {
        if let Some(call) = &self.active_call {
            return Some((
                call.node.label().to_string(),
                format!("{} {}", call.verb, call.target),
            ));
        }
        self.recent.front().map(|s| {
            (
                s.node.label().to_string(),
                format!("{} {}", s.verb, s.target),
            )
        })
    }

    pub(crate) fn camera_label(&self) -> Option<String> {
        Some(self.active_node.label().to_string())
    }

    pub(crate) fn note_serving(&mut self, serving: Serving) {
        self.lead_key = serving.lead.key;
        self.lead_label = serving
            .lead
            .model
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(serving.lead.label);
        self.seat_count = serving.seats.len().max(1);
        let was_running = self.turn_running;
        self.turn_running = serving.turn;
        if serving.turn {
            self.ever_active = true;
            if !was_running && self.active_call.is_none() {
                self.move_to(
                    if self.seat_count > 1 {
                        Station::RoundTable
                    } else {
                        Station::Keep
                    },
                    OrreryNode::Core,
                );
            }
        }
        self.publish_telemetry();
    }

    pub(crate) fn note_health(&mut self, health: Health) {
        self.memory_health = health.memory;
        self.atlas_health = health.atlas;
        self.clerk_health = health.clerk;
    }

    pub(crate) fn note_loop_facts(&mut self, facts: LoopFacts) {
        if facts.promotions > self.loop_info.promotions {
            let _ = self.momentum.observe_breakthrough("loop promotion");
            self.burst_ticks_left = BURST_TICKS;
        }
        self.loop_info = LoopSummary {
            active: facts.active,
            iteration: facts.iteration,
            phase: facts.phase,
            promotions: facts.promotions,
        };
        if facts.active {
            self.ever_active = true;
        }
        self.publish_telemetry();
    }

    pub(crate) fn note_loop_iteration(&mut self, iteration: usize) {
        self.ever_active = true;
        self.loop_info.active = true;
        self.loop_info.iteration = iteration;
        self.publish_telemetry();
    }

    pub(crate) fn note_turn_usage(&mut self, cache: u64, fresh: u64) {
        self.progress.cache_tokens = self.progress.cache_tokens.saturating_add(cache);
        self.progress.fresh_tokens = self.progress.fresh_tokens.saturating_add(fresh);
        self.publish_telemetry();
    }

    pub(crate) fn note_call(&mut self, id: &str, name: &str, args: &str) {
        if !id.is_empty() && self.last_call_id.as_deref() == Some(id) {
            return;
        }
        if !id.is_empty() {
            self.last_call_id = Some(id.to_string());
        }
        self.ever_active = true;
        self.turn_running = true;
        self.last_turn_ok = None;

        let activity = classify_computer_activity(name, args);
        let station = Station::from_subsystem(activity.subsystem);
        let target = summarize_target(name, args);
        let node = station.to_orrery_node(activity.bay_verb, &target);
        self.move_to(station, node);
        self.progress.station_visits[station.index()] =
            self.progress.station_visits[station.index()].saturating_add(1);
        self.progress.node_visits[node.index()] =
            self.progress.node_visits[node.index()].saturating_add(1);

        if let Some(path) = extract_file_path(args)
            && self.touched_files.len() < MAX_TRACKED_FILES
        {
            self.touched_files.insert(path);
        }

        let sig = (station, target.clone());
        if self.last_call_sig.as_ref() == Some(&sig) {
            self.same_call_streak = self.same_call_streak.saturating_add(1);
        } else {
            self.last_call_sig = Some(sig);
            self.same_call_streak = 1;
        }

        self.active_call = Some(ActiveCall {
            id: id.to_string(),
            station,
            node,
            verb: activity.bay_verb,
            target,
            started_at: Instant::now(),
        });
        self.publish_telemetry();
    }

    pub(crate) fn note_result(&mut self, id: &str, name: Option<&str>, ok: bool) {
        if !id.is_empty() && self.last_result_id.as_deref() == Some(id) {
            return;
        }
        if !id.is_empty() {
            self.last_result_id = Some(id.to_string());
        }
        if ok {
            self.progress.tools_ok = self.progress.tools_ok.saturating_add(1);
            self.consecutive_errors = 0;
        } else {
            self.progress.tools_err = self.progress.tools_err.saturating_add(1);
            self.consecutive_errors = self.consecutive_errors.saturating_add(1);
        }

        let finished = match &self.active_call {
            Some(call) if call.id == id || id.is_empty() => self.active_call.take(),
            _ => None,
        };

        let (station, node, verb, target) = if let Some(call) = finished {
            (call.station, call.node, call.verb, call.target)
        } else {
            let tool = name.unwrap_or("tool");
            let act = classify_computer_activity(tool, "");
            let st = Station::from_subsystem(act.subsystem);
            let nd = st.to_orrery_node(act.bay_verb, tool);
            (st, nd, act.bay_verb, tool.to_string())
        };

        let before_seq = self.momentum.snapshot().breakthrough_seq;
        if station == Station::Smithy || node == OrreryNode::Verify {
            let _ = self.momentum.observe_verifier(ok);
        } else {
            let _ = self.momentum.observe_tool(ok);
        }
        if self.momentum.snapshot().breakthrough_seq > before_seq {
            self.burst_ticks_left = BURST_TICKS;
        }

        self.recent.push_front(ActivityStep {
            station,
            node,
            verb,
            target,
            ok,
        });
        while self.recent.len() > MAX_RECENT_STEPS {
            self.recent.pop_back();
        }
        self.publish_telemetry();
    }

    pub(crate) fn note_turn_ended(&mut self, ok: bool) {
        self.turn_running = false;
        self.active_call = None;
        self.last_turn_ok = Some(ok);
        self.progress.turns_completed = self.progress.turns_completed.saturating_add(1);
        if ok {
            self.consecutive_errors = 0;
            self.same_call_streak = 0;
            if self.momentum.observe_clean_ship() {
                self.burst_ticks_left = BURST_TICKS;
            }
        }
        self.move_to(Station::Keep, OrreryNode::Core);
        self.publish_telemetry();
    }

    pub(crate) fn on_feed(&mut self, event: Feed<'_>) {
        match event {
            Feed::Ticks(n) => self.advance_ticks(n),
            Feed::ToolCall { id, name, args, .. } => {
                self.note_call(&id.0, name, args);
            }
            Feed::ToolResult {
                id, name, outcome, ..
            } => {
                let ok = outcome.attributable_success();
                self.note_result(&id.0, Some(name), ok);
            }
            Feed::Notice { text, .. } => {
                let trimmed = text.trim();
                if !trimmed.is_empty() && !is_internal_debug_notice(trimmed) {
                    self.last_notice = Some(truncate_chars(trimmed, 48));
                }
            }
            Feed::Compacted => {
                self.progress.compactions = self.progress.compactions.saturating_add(1);
                self.compact_flash_ticks = 12;
                self.move_to(Station::Chapel, OrreryNode::Mem);
                self.publish_telemetry();
            }
            Feed::Evidence(ev) => {
                self.progress.evidence = ev;
            }
            Feed::TurnEnded { ok, .. } => {
                self.note_turn_ended(ok);
            }
            Feed::LoopIdle => {
                self.loop_info.active = false;
                self.publish_telemetry();
            }
            Feed::Lesson(_) | Feed::Workspace(_) => {}
        }
    }

    pub(crate) fn advance_ticks(&mut self, n: u32) {
        self.tick_counter = self.tick_counter.saturating_add(u64::from(n.max(1)));
        self.travel_ticks_left = self.travel_ticks_left.saturating_sub(n.min(255) as u8);
        self.compact_flash_ticks = self.compact_flash_ticks.saturating_sub(n.min(255) as u8);
        self.burst_ticks_left = self.burst_ticks_left.saturating_sub(n.min(255) as u8);
    }

    fn move_to(&mut self, next: Station, node: OrreryNode) {
        if next != self.station {
            self.prev_station = self.station;
            self.station = next;
            self.travel_ticks_left = TRAVEL_TICKS;
        }
        if node != self.active_node {
            self.prev_node = self.active_node;
            self.active_node = node;
            self.travel_ticks_left = TRAVEL_TICKS;
        }
    }

    pub(crate) fn mood_at(&self, now: Instant) -> VisualMood {
        if let Some(call) = &self.active_call {
            let waited = now.saturating_duration_since(call.started_at).as_secs();
            if waited >= STALL_WARN_SECS {
                return VisualMood::Stuck(StuckReason::LongWaitSecs(waited));
            }
        }
        if self.consecutive_errors >= ERROR_STUCK_THRESHOLD {
            return VisualMood::Stuck(StuckReason::ConsecutiveErrors(self.consecutive_errors));
        }
        if self.turn_running && self.same_call_streak >= REPEAT_STUCK_THRESHOLD {
            return VisualMood::Stuck(StuckReason::RepeatedCall(self.same_call_streak));
        }
        if self.active_call.is_some() {
            return VisualMood::Working;
        }
        if self.turn_running {
            return VisualMood::Thinking;
        }
        match self.last_turn_ok {
            Some(true) => VisualMood::DoneOk,
            Some(false) => VisualMood::DoneFault,
            None => VisualMood::Idle,
        }
    }

    pub(crate) fn semantics(&self) -> serde_json::Value {
        let mood = self.mood_at(Instant::now());
        serde_json::json!({
            "kind": "mini-stage",
            "station": self.active_node.label(),
            "mood": format!("{mood:?}"),
            "model": self.lead_label,
            "seats": self.seat_count,
            "tools_ok": self.progress.tools_ok,
            "tools_err": self.progress.tools_err,
            "turns": self.progress.turns_completed,
            "compactions": self.progress.compactions,
            "files": self.touched_files.len(),
        })
    }

    /// Format the Concept J bottom-right functional readout line:
    /// e.g. `BUILD → VERIFY · 4 files · 94% cache · 2.0x`
    pub(crate) fn functional_status_line(&self, mood: &VisualMood) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(4);
        match mood {
            VisualMood::Stuck(reason) => {
                parts.push(format!("▲ {}", reason.badge()));
            }
            VisualMood::Working => {
                if self.prev_node != self.active_node {
                    parts.push(format!(
                        "{} → {}",
                        self.prev_node.label(),
                        self.active_node.label()
                    ));
                } else {
                    parts.push(self.active_node.label().to_string());
                }
                if let Some(call) = &self.active_call
                    && !call.target.is_empty()
                {
                    parts.push(truncate_chars(&call.target, 22));
                }
            }
            VisualMood::Thinking => {
                if self.loop_info.active {
                    parts.push(format!("Core · loop #{}", self.loop_info.iteration));
                } else {
                    parts.push("Core · THINK".to_string());
                }
            }
            VisualMood::DoneOk => {
                if self.prev_node != OrreryNode::Core && self.prev_node != self.active_node {
                    parts.push(format!("{} → VERIFY", self.prev_node.label()));
                } else {
                    parts.push("Core · VERIFIED".to_string());
                }
            }
            VisualMood::DoneFault => {
                parts.push("Core · CHECK".to_string());
            }
            VisualMood::Idle => {
                parts.push("Core · idle".to_string());
            }
        }

        let files = self.touched_files.len();
        if files > 0 {
            parts.push(if files == 1 {
                "1 file".to_string()
            } else {
                format!("{files} files")
            });
        }
        if let Some(pct) = self.progress.cache_hit_pct() {
            parts.push(format!("{pct}% cache"));
        }
        let snap = self.momentum.snapshot();
        if snap.tier > MomentumTier::Cold || self.ever_active {
            parts.push(snap.tier.multiplier_text().to_string());
        }
        parts.join(" · ")
    }

    fn publish_telemetry(&self) {
        let now = Instant::now();
        let mood = self.mood_at(now);
        let snap = self.momentum.snapshot();
        let tier = match snap.tier {
            MomentumTier::Cold => 0,
            MomentumTier::Spark => 1,
            MomentumTier::LockedIn => 2,
            MomentumTier::OnFire => 3,
            MomentumTier::Overdrive => 4,
        };
        let (verb, target) = self
            .active_call
            .as_ref()
            .map(|c| (c.verb.to_string(), c.target.clone()))
            .unwrap_or_default();
        let mut recent_steps = Vec::with_capacity(6);
        if let Some(call) = &self.active_call {
            recent_steps.push(RecentStep {
                node: call.node,
                verb: call.verb.to_string(),
                target: call.target.clone(),
                active: true,
                ok: true,
            });
        }
        for step in self.recent.iter().rev().take(5) {
            recent_steps.push(RecentStep {
                node: step.node,
                verb: step.verb.to_string(),
                target: step.target.clone(),
                active: false,
                ok: step.ok,
            });
        }
        note_stage_telemetry(StageTelemetry {
            active_node: self.active_node,
            prev_node: self.prev_node,
            node_visits: self.progress.node_visits,
            turn_running: self.turn_running,
            active_tool: self.active_call.is_some(),
            stuck: matches!(mood, VisualMood::Stuck(_)),
            done_ok: matches!(mood, VisualMood::DoneOk) || self.burst_ticks_left > 0,
            done_fault: matches!(mood, VisualMood::DoneFault),
            files_touched: self.touched_files.len() as u32,
            cache_hit_pct: self.progress.cache_hit_pct(),
            momentum_mult_tenths: (snap.tier.multiplier_x100() / 10) as u16,
            momentum_tier: tier,
            breakthrough_seq: snap.breakthrough_seq,
            status_line: self.functional_status_line(&mood),
            active_verb: verb,
            active_target: target,
            recent_steps,
        });
    }

    /// Paint the borderless frozen-lake Orrery into `area`.
    /// - In `angel-glass`: transparent canvas (`Color::Reset`), crisp floating node labels
    ///   aligned with the GPU subsurface stars (`z = -30..-10`) + bottom-right telemetry line.
    /// - In plain terminals: full `dotmax` 2×4 Braille 45°-chamfered etched circuit + stars +
    ///   node labels + bottom-right telemetry line.
    pub(crate) fn draw(&mut self, frame: &mut Frame, area: Rect, facts: &StageFacts) -> bool {
        if area.width < 12 || area.height < 5 {
            return false;
        }
        self.publish_telemetry();
        frame.render_widget(Clear, area);

        let now = Instant::now();
        let mood = self.mood_at(now);
        let animated = facts.motion != MotionMode::Off;
        let phase = if animated { self.tick_counter } else { 0 };
        let glass_active = crate::ui::glass::active();

        if area.height >= 4 {
            if !glass_active {
                self.draw_dotmax_circuit(frame, area, &mood, phase);
            }
            self.draw_orrery_labels(frame, area, &mood, glass_active);
        }
        true
    }

    fn node_cell(&self, area: Rect, node: OrreryNode) -> (i32, i32) {
        node.cell_anchor(area)
    }

    fn draw_dotmax_circuit(
        &self,
        frame: &mut Frame,
        area: Rect,
        mood: &VisualMood,
        phase: u64,
    ) {
        let Ok(mut grid) = BrailleGrid::new(usize::from(area.width), usize::from(area.height))
        else {
            return;
        };
        let to_dot = |node: OrreryNode| -> [f32; 2] {
            let (cx, cy) = self.node_cell(
                Rect::new(area.x, area.y, area.width, area.height.saturating_add(1)),
                node,
            );
            [
                ((cx - i32::from(area.x)).clamp(0, i32::from(area.width) - 1) * 2 + 1) as f32,
                ((cy - i32::from(area.y)).clamp(0, i32::from(area.height) - 1) * 4 + 2) as f32,
            ]
        };

        let dim_rgb = dotmax::Color::rgb(62, 86, 106);
        let draw_path = |grid: &mut BrailleGrid, pts: &[[f32; 2]], color: dotmax::Color| {
            for seg in pts.windows(2) {
                let _ = draw_line_colored(
                    grid,
                    seg[0][0].round() as i32,
                    seg[0][1].round() as i32,
                    seg[1][0].round() as i32,
                    seg[1][1].round() as i32,
                    color,
                    None,
                );
            }
        };

        let core = to_dot(OrreryNode::Core);
        let dot_w = (usize::from(area.width) * 2) as f32;
        let dot_h = (usize::from(area.height) * 4) as f32;

        // Composer-right-edge → Core conduit emerging at the composer's vertical midpoint
        let comp_entry = [0.0, (dot_h - 6.0).max(dot_h * 0.86)];
        draw_path(&mut grid, &chamfer_45(comp_entry, core), dim_rgb);

        // Core → top vertical Fantasia conduit aligned directly with the Fantasia gutter center
        let gutter_w = crate::ui::behavior_state::fantasia_gutter_width(
            area.width.saturating_sub(1),
        );
        let fantasia_x = if gutter_w > 0 {
            (f32::from(gutter_w) * 1.0).clamp(3.0, dot_w - 2.0)
        } else {
            5.0f32.min(dot_w - 2.0)
        };
        let fantasia_join = [fantasia_x, 0.0];
        draw_path(&mut grid, &chamfer_45(core, fantasia_join), dim_rgb);

        let routes: [(OrreryNode, OrreryNode); 5] = [
            (OrreryNode::Core, OrreryNode::Read),
            (OrreryNode::Core, OrreryNode::Build),
            (OrreryNode::Build, OrreryNode::Verify),
            (OrreryNode::Core, OrreryNode::Net),
            (OrreryNode::Core, OrreryNode::Mem),
        ];

        let active_work = matches!(mood, VisualMood::Working | VisualMood::Thinking);
        for (from, to) in routes {
            let pts = chamfer_45(to_dot(from), to_dot(to));
            let is_hot = (self.active_node == to
                && (self.prev_node == from || from == OrreryNode::Core))
                || (self.active_node == OrreryNode::Verify
                    && ((from == OrreryNode::Core && to == OrreryNode::Build)
                        || (from == OrreryNode::Build && to == OrreryNode::Verify)));
            let color = if is_hot && (active_work || self.burst_ticks_left > 0) {
                if matches!(mood, VisualMood::Stuck(_)) {
                    dotmax::Color::rgb(245, 140, 72)
                } else {
                    orrery_dotmax_color(to)
                }
            } else {
                dim_rgb
            };
            draw_path(&mut grid, &pts, color);

            // Traveling light pulse packet along active route
            if is_hot && active_work {
                let k = ((phase as f32 * 0.08) % 1.0).clamp(0.0, 1.0);
                let p = polyline_point_at(&pts, k);
                let px = (p[0].round() as isize).clamp(0, dot_w as isize - 1) as usize;
                let py = (p[1].round() as isize).clamp(0, dot_h as isize - 1) as usize;
                let _ = grid.set_dot(px, py);
                let _ = grid.set_cell_color(px / 2, py / 4, dotmax::Color::rgb(255, 240, 196));
            }
        }

        // Subtle right-edge fan-out PCB stubs
        let verify = to_dot(OrreryNode::Verify);
        let mem = to_dot(OrreryNode::Mem);
        draw_path(&mut grid, &[verify, [dot_w - 2.0, verify[1]]], dim_rgb);
        draw_path(&mut grid, &[mem, [dot_w - 2.0, mem[1]]], dim_rgb);

        // Blit BrailleGrid onto Ratatui buffer with transparent (`Color::Reset`) background!
        let buf = frame.buffer_mut();
        for cy in 0..usize::from(area.height) {
            for cx in 0..usize::from(area.width) {
                let ch = grid.get_char(cx, cy);
                if ch == '⠀' {
                    continue;
                }
                let fg = grid
                    .get_color(cx, cy)
                    .map(|c| Color::Rgb(c.r, c.g, c.b))
                    .unwrap_or(ETCHED_DIM);
                if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
                    cell.set_char(ch).set_fg(fg).set_bg(Color::Reset);
                }
            }
        }
    }

    fn draw_orrery_labels(
        &self,
        frame: &mut Frame,
        area: Rect,
        mood: &VisualMood,
        glass_active: bool,
    ) {
        let buf = frame.buffer_mut();
        let active_work =
            matches!(mood, VisualMood::Working | VisualMood::Thinking) || self.burst_ticks_left > 0;
        for node in OrreryNode::ALL {
            let (cx, cy) = self.node_cell(area, node);
            let active = node == self.active_node && active_work;
            let visited = self.progress.node_visits[node.index()] > 0;
            let accent = orrery_ratatui_color(node);

            // Plain terminal paints crisp star glyph directly at the anchor;
            // in Glass mode the GPU renders the gleaming subsurface star at `z = -27`.
            if !glass_active {
                let glyph = if node == OrreryNode::Core || active {
                    "✦"
                } else if visited {
                    "✧"
                } else {
                    "·"
                };
                let glyph_color = if active {
                    if matches!(mood, VisualMood::Stuck(_)) {
                        FAULT_RED
                    } else {
                        accent
                    }
                } else if node == OrreryNode::Core {
                    HUD_PHOSPHOR
                } else if visited {
                    NODE_VISITED
                } else {
                    NODE_IDLE
                };
                set_str(
                    buf,
                    area,
                    cx,
                    cy,
                    glyph,
                    Style::default()
                        .fg(glyph_color)
                        .add_modifier(if active || node == OrreryNode::Core {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );
            }

            // Match Concept J label placement in clean open obsidian ice:
            // READ & VERIFY sit cleanly above their stars; Core, BUILD, MEM, NET sit cleanly beneath.
            let label = node.label();
            let (label_x, label_y) = match node {
                OrreryNode::Read | OrreryNode::Verify => (
                    cx - (label.len() as i32 / 2),
                    (cy - 1).max(i32::from(area.y)),
                ),
                OrreryNode::Core | OrreryNode::Build | OrreryNode::Net | OrreryNode::Mem => (
                    cx - (label.len() as i32 / 2),
                    (cy + 1).min(i32::from(area.bottom()).saturating_sub(1)),
                ),
            };
            let label_color = if active {
                HUD_TEXT
            } else if node == OrreryNode::Core {
                Color::Rgb(178, 206, 224)
            } else if visited {
                NODE_VISITED
            } else {
                NODE_IDLE
            };
            let style = if active {
                Style::default()
                    .fg(label_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(label_color)
            };
            set_str(buf, area, label_x, label_y, label, style);
        }
    }
}

fn orrery_dotmax_color(node: OrreryNode) -> dotmax::Color {
    match node {
        OrreryNode::Core => dotmax::Color::rgb(122, 230, 255),
        OrreryNode::Read => dotmax::Color::rgb(96, 208, 250),
        OrreryNode::Build => dotmax::Color::rgb(255, 186, 72),
        OrreryNode::Verify => dotmax::Color::rgb(64, 240, 170),
        OrreryNode::Net => dotmax::Color::rgb(96, 184, 250),
        OrreryNode::Mem => dotmax::Color::rgb(138, 188, 246),
    }
}

fn orrery_ratatui_color(node: OrreryNode) -> Color {
    match node {
        OrreryNode::Core => HUD_PHOSPHOR,
        OrreryNode::Read => HUD_BLUE,
        OrreryNode::Build => HUD_GOLD,
        OrreryNode::Verify => HUD_VERIFIED,
        OrreryNode::Net => HUD_PURPLE,
        OrreryNode::Mem => COMPACT_VIOLET,
    }
}

fn set_str(
    buf: &mut ratatui::buffer::Buffer,
    bounds: Rect,
    x: i32,
    y: i32,
    text: &str,
    style: Style,
) {
    if y < i32::from(bounds.y) || y >= i32::from(bounds.y + bounds.height) {
        return;
    }
    let min_x = i32::from(bounds.x);
    let max_x = i32::from(bounds.x + bounds.width);
    let mut cx = x;
    for ch in text.chars() {
        if cx >= min_x && cx < max_x {
            if let Some(cell) = buf.cell_mut((cx as u16, y as u16)) {
                cell.set_char(ch).set_style(style).set_bg(Color::Reset);
            }
        }
        cx += 1;
    }
}

fn extract_file_path(args: &str) -> Option<String> {
    let val = serde_json::from_str::<serde_json::Value>(args.trim()).ok()?;
    for key in ["path", "file", "file_path", "target"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn summarize_target(name: &str, args: &str) -> String {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return name.to_string();
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        for key in ["path", "file", "command", "cmd", "query", "pattern", "url"] {
            if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
                let compact = s.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty() {
                    return truncate_chars(&compact, 42);
                }
            }
        }
    }
    let compact = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&compact, 42)
}

fn is_internal_debug_notice(text: &str) -> bool {
    text.starts_with("cache ledger:")
        || text.starts_with("cache-stable:")
        || text.starts_with("workspace_identity:")
        || text.starts_with("warpath ")
        || text.starts_with("tool-call identity repair:")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i + 1 >= max_chars && s.chars().count() > max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Expose a duration helper for tests/callers inspecting stall thresholds.
#[cfg(test)]
fn backdate_active_call(stage: &mut MiniStage, secs_ago: u64) {
    if let Some(call) = &mut stage.active_call {
        call.started_at = Instant::now()
            .checked_sub(Duration::from_secs(secs_ago))
            .unwrap_or_else(Instant::now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::behavior_state::{FantasiaState, render_fantasia_braille};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn render_text(stage: &mut MiniStage, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let facts = StageFacts {
            motion: MotionMode::Full,
            scenery_relaxed: false,
            compose_allowed: true,
            comp_mode: false,
            follow_agent: true,
            look_yaw: 0.0,
            look_pitch: 0.0,
            fov: 60.0,
            yaw_offset: 0.0,
            cue: angel_plug::stage::StageCue::None,
            occluders: Vec::new(),
            workspace: std::path::PathBuf::new(),
        };
        terminal
            .draw(|frame| {
                let area = frame.area();
                assert!(stage.draw(frame, area, &facts));
            })
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn renders_borderless_orrery_nodes_and_routes_live_calls() {
        let mut stage = MiniStage::default();
        assert!(stage.is_idle_before_first_work());

        stage.note_call("c1", "read_file", r#"{"path":"src/main.rs"}"#);
        assert!(!stage.is_idle_before_first_work());
        assert_eq!(stage.active_node, OrreryNode::Read);

        let frame = render_text(&mut stage, 56, 16);
        for label in ["Core", "READ", "BUILD", "VERIFY", "NET", "MEM"] {
            assert!(frame.contains(label), "missing node {label} in:\n{frame}");
        }
        assert!(
            !frame.contains("0% cache") && !frame.contains("Core · idle"),
            "Orrery canvas must stay free of micro-footer text clutter:\n{frame}"
        );
        assert!(
            frame.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c)),
            "plain terminal fallback must paint dotmax Braille traces"
        );

        stage.note_result("c1", Some("read_file"), true);
        stage.note_call("c2", "str_replace", r#"{"path":"src/lib.rs"}"#);
        assert_eq!(stage.active_node, OrreryNode::Build);
        assert_eq!(stage.prev_node, OrreryNode::Read);

        stage.note_result("c2", Some("str_replace"), true);
        stage.note_call("c3", "shell", r#"{"command":"cargo test -p angel-gpu"}"#);
        assert_eq!(stage.active_node, OrreryNode::Verify);
        assert_eq!(stage.prev_node, OrreryNode::Build);

        let status = stage.functional_status_line(&stage.mood_at(Instant::now()));
        assert!(status.contains("BUILD → VERIFY"), "{status}");
        assert!(status.contains("2 files"), "{status}");
    }

    #[test]
    fn detects_stuck_on_consecutive_errors_repeats_and_long_wait() {
        let mut stage = MiniStage::default();
        stage.note_call("e1", "shell", r#"{"command":"cargo test"}"#);
        stage.note_result("e1", Some("shell"), false);
        stage.note_call("e2", "shell", r#"{"command":"cargo test"}"#);
        stage.note_result("e2", Some("shell"), false);
        assert_eq!(
            stage.mood_at(Instant::now()),
            VisualMood::Stuck(StuckReason::ConsecutiveErrors(2))
        );
        let status = stage.functional_status_line(&stage.mood_at(Instant::now()));
        assert!(status.contains("STUCK? 2x ERR"), "{status}");

        stage.note_call("ok1", "read_file", r#"{"path":"a.rs"}"#);
        stage.note_result("ok1", Some("read_file"), true);
        stage.note_call("r2", "read_file", r#"{"path":"a.rs"}"#);
        stage.note_result("r2", Some("read_file"), true);
        stage.note_call("r3", "read_file", r#"{"path":"a.rs"}"#);
        assert_eq!(
            stage.mood_at(Instant::now()),
            VisualMood::Stuck(StuckReason::RepeatedCall(3))
        );

        let mut slow = MiniStage::default();
        slow.note_call("w1", "web_fetch", r#"{"url":"https://example.com"}"#);
        backdate_active_call(&mut slow, STALL_WARN_SECS + 5);
        assert!(matches!(
            slow.mood_at(Instant::now()),
            VisualMood::Stuck(StuckReason::LongWaitSecs(_))
        ));
    }

    #[test]
    fn fantasia_braille_renders_all_six_states() {
        for state in [
            FantasiaState::Rest,
            FantasiaState::Thinking,
            FantasiaState::Reading,
            FantasiaState::Building,
            FantasiaState::Verified,
            FantasiaState::Tension,
        ] {
            let mut terminal = Terminal::new(TestBackend::new(6, 12)).unwrap();
            terminal
                .draw(|frame| render_fantasia_braille(frame, frame.area(), state, 1.25, 0.2))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(
                text.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c)),
                "Fantasia state {state:?} must paint dotmax Braille"
            );
        }
    }
}
