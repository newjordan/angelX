//! Receipt-grounded behavioral reward & momentum engine.
//!
//! Tracks objective, verifiable progress during an agent turn or competition
//! loop — clean tool runs, first workspace strike, passing verifiers,
//! red-to-green recoveries, fast hypothesis pivots, frontier breakthroughs, and
//! verified clean closeouts — and turns those receipts into two outputs:
//!
//! 1. **Compact dynamic model feedback** (appended only on meaningful state
//!    transitions, never mutating the static `input[0]` system prompt so prompt
//!    prefix caching stays 100% intact): reinforces empirical verification,
//!    rewards fast pruning over thrashing, and nudges end-to-end verification
//!    before closeout.
//! 2. **Live UI & dotmax telemetry** (`MomentumSnapshot` over `TurnEvent`):
//!    drives phosphor streak surges, breakthrough bursts, heat-warning pulses,
//!    and Mini-Stage momentum badges in both normal and `--comp` modes.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentumTier {
    #[default]
    Cold,
    Spark,
    LockedIn,
    OnFire,
    Overdrive,
}

impl MomentumTier {
    pub const fn from_streak(streak: u32) -> Self {
        match streak {
            0 => Self::Cold,
            1..=2 => Self::Spark,
            3..=5 => Self::LockedIn,
            6..=9 => Self::OnFire,
            _ => Self::Overdrive,
        }
    }

    /// XP multiplier expressed in hundredths (`100` = 1.00x, `300` = 3.00x).
    pub const fn multiplier_x100(self) -> u64 {
        match self {
            Self::Cold => 100,
            Self::Spark => 125,
            Self::LockedIn => 150,
            Self::OnFire => 200,
            Self::Overdrive => 300,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cold => "COLD",
            Self::Spark => "SPARK",
            Self::LockedIn => "LOCKED IN",
            Self::OnFire => "ON FIRE",
            Self::Overdrive => "OVERDRIVE",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Cold => "COLD",
            Self::Spark => "SPARK",
            Self::LockedIn => "LOCKED",
            Self::OnFire => "FIRE",
            Self::Overdrive => "OVRDRV",
        }
    }

    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Cold => "·",
            Self::Spark => "✦",
            Self::LockedIn => "⚡",
            Self::OnFire => "★",
            Self::Overdrive => "❖",
        }
    }

    pub const fn multiplier_text(self) -> &'static str {
        match self {
            Self::Cold => "1.0x",
            Self::Spark => "1.25x",
            Self::LockedIn => "1.5x",
            Self::OnFire => "2.0x",
            Self::Overdrive => "3.0x",
        }
    }

    /// Normalized `[0.0, 1.0]` intensity level for dotmax visual shaders.
    pub const fn intensity(self) -> f32 {
        match self {
            Self::Cold => 0.15,
            Self::Spark => 0.35,
            Self::LockedIn => 0.60,
            Self::OnFire => 0.85,
            Self::Overdrive => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bounty {
    FirstStrike,
    VerifiedGreen,
    CleanRecovery,
    FastPivot,
    FrontierBreakthrough,
    CleanShip,
}

impl Bounty {
    pub const fn id(self) -> &'static str {
        match self {
            Self::FirstStrike => "FIRST_STRIKE",
            Self::VerifiedGreen => "VERIFIED_GREEN",
            Self::CleanRecovery => "CLEAN_RECOVERY",
            Self::FastPivot => "FAST_PIVOT",
            Self::FrontierBreakthrough => "FRONTIER_BREAKTHROUGH",
            Self::CleanShip => "CLEAN_SHIP",
        }
    }

    pub const fn base_xp(self) -> u64 {
        match self {
            Self::FirstStrike => 20,
            Self::VerifiedGreen => 50,
            Self::CleanRecovery => 80,
            Self::FastPivot => 35,
            Self::FrontierBreakthrough => 150,
            Self::CleanShip => 100,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MomentumSnapshot {
    pub xp: u64,
    pub streak: u32,
    pub best_streak: u32,
    pub tier: MomentumTier,
    pub consecutive_failures: u32,
    pub combo_broken: bool,
    pub verified_passes: u32,
    pub recoveries: u32,
    pub pivots: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bounties: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_bounty: Option<String>,
    /// Monotonic counter bumped whenever a green verifier, bounty, or frontier
    /// breakthrough lands — drives celebratory dotmax burst animations.
    #[serde(default)]
    pub breakthrough_seq: u32,
}

impl MomentumSnapshot {
    pub fn payload_bytes(&self) -> usize {
        64 + self.bounties.iter().map(String::len).sum::<usize>()
    }

    /// 5-cell rising dotmax braille momentum equalizer (`⣀ → ⣤ → ⣶ → ⣷ → ⣿`)
    /// tracking live streak saturation from 0 to Overdrive (10+), or an alarm
    /// pattern (`⠛⠒⠛⠒⠛`) during combo-broken heat warnings.
    pub fn spark_gauge(&self) -> String {
        if self.combo_broken && self.consecutive_failures >= 2 {
            return "⠛⠒⠛⠒⠛".to_string();
        }
        const LEVELS: [char; 5] = ['⣀', '⣤', '⣶', '⣷', '⣿'];
        let units = self.streak.min(10) as usize * 2; // 0..=20 quarter-cell units across 5 cells
        let mut out = String::with_capacity(15);
        for cell in 0..5 {
            let cell_units = units.saturating_sub(cell * 4).min(4);
            out.push(LEVELS[cell_units]);
        }
        out
    }

    /// Compact single-line HUD tag suitable for transcript status rails & Mini-Stage.
    pub fn hud_tag(&self) -> String {
        if self.combo_broken && self.consecutive_failures >= 2 {
            return format!(
                "{} ! HEAT {}err · {} XP",
                self.spark_gauge(),
                self.consecutive_failures,
                self.xp
            );
        }
        if self.xp == 0 && self.streak == 0 {
            return String::new();
        }
        format!(
            "{} {} {} {} · {}x · {} XP",
            self.spark_gauge(),
            self.tier.glyph(),
            self.tier.short_label(),
            self.streak,
            self.tier.multiplier_text().trim_end_matches('x'),
            self.xp
        )
    }
}

/// Whether dynamic model-facing reward cues are enabled.
/// UI telemetry (`TurnEvent::Momentum`) stays active regardless so dotmax
/// feedback indicators always reflect live progress.
pub fn reward_feedback_enabled() -> bool {
    match std::env::var("ANGEL_REWARD_FEEDBACK") {
        Ok(raw) => !matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

#[derive(Clone, Debug, Default)]
pub struct MomentumEngine {
    snap: MomentumSnapshot,
    had_red_verifier: bool,
    pivot_awarded_for_red: bool,
    break_cue_emitted: bool,
    last_announced_tier: MomentumTier,
    last_mutation_awarded: bool,
}

impl MomentumEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed a new loop iteration from persistent loop momentum so multi-iteration
    /// competitions preserve XP, best streak, and unlocked bounties.
    pub fn from_snapshot(mut snap: MomentumSnapshot) -> Self {
        snap.tier = MomentumTier::from_streak(snap.streak);
        let tier = snap.tier;
        Self {
            snap,
            had_red_verifier: false,
            pivot_awarded_for_red: false,
            break_cue_emitted: false,
            last_announced_tier: tier,
            last_mutation_awarded: false,
        }
    }

    pub fn snapshot(&self) -> MomentumSnapshot {
        self.snap.clone()
    }

    fn award_scaled(&mut self, base: u64) -> u64 {
        let gained = base.saturating_mul(self.snap.tier.multiplier_x100()) / 100;
        self.snap.xp = self.snap.xp.saturating_add(gained.max(1));
        gained.max(1)
    }

    fn unlock_bounty(&mut self, bounty: Bounty) -> Option<u64> {
        let id = bounty.id();
        if self.snap.bounties.iter().any(|existing| existing == id) {
            return None;
        }
        self.snap.bounties.push(id.to_string());
        self.snap.last_bounty = Some(id.to_string());
        self.snap.breakthrough_seq = self.snap.breakthrough_seq.saturating_add(1);
        Some(self.award_scaled(bounty.base_xp()))
    }

    fn bump_streak(&mut self, delta: u32) -> bool {
        self.snap.streak = self.snap.streak.saturating_add(delta);
        if self.snap.streak > self.snap.best_streak {
            self.snap.best_streak = self.snap.streak;
        }
        self.snap.consecutive_failures = 0;
        self.snap.combo_broken = false;
        self.break_cue_emitted = false;
        let next_tier = MomentumTier::from_streak(self.snap.streak);
        let tier_up = next_tier > self.snap.tier;
        self.snap.tier = next_tier;
        tier_up
    }

    /// Record a successful workspace edit/mutation.
    pub fn observe_mutation(&mut self) -> Option<String> {
        if !self.last_mutation_awarded {
            self.last_mutation_awarded = true;
            self.bump_streak(1);
            let _ = self.unlock_bounty(Bounty::FirstStrike);
        }
        if self.had_red_verifier && !self.pivot_awarded_for_red && self.snap.consecutive_failures <= 2
        {
            self.pivot_awarded_for_red = true;
            self.snap.pivots = self.snap.pivots.saturating_add(1);
            let bonus = self
                .unlock_bounty(Bounty::FastPivot)
                .unwrap_or_else(|| self.award_scaled(20));
            if reward_feedback_enabled() {
                return Some(format!(
                    "[momentum] FAST_PIVOT (+{bonus} XP · total {} XP) — test this targeted fix cleanly to lock in CLEAN_RECOVERY (+80 XP).",
                    self.snap.xp
                ));
            }
        }
        None
    }

    /// Record a normal (non-verifier) tool execution outcome.
    pub fn observe_tool(&mut self, ok: bool) -> Option<String> {
        if ok {
            let tier_up = self.bump_streak(1);
            self.award_scaled(5);
            if tier_up
                && self.snap.tier >= MomentumTier::OnFire
                && self.snap.tier > self.last_announced_tier
            {
                self.last_announced_tier = self.snap.tier;
                if reward_feedback_enabled() {
                    return Some(format!(
                        "[momentum] {} {} (streak {} · {} · {} XP) — keep empirical verification tight.",
                        self.snap.tier.glyph(),
                        self.snap.tier.label(),
                        self.snap.streak,
                        self.snap.tier.multiplier_text(),
                        self.snap.xp
                    ));
                }
            }
            None
        } else {
            self.record_failure()
        }
    }

    /// Record a real verifier / test / build receipt.
    pub fn observe_verifier(&mut self, passed: bool) -> Option<String> {
        if passed {
            let tier_up = self.bump_streak(2);
            self.snap.verified_passes = self.snap.verified_passes.saturating_add(1);
            self.snap.breakthrough_seq = self.snap.breakthrough_seq.saturating_add(1);
            let recovered = self.had_red_verifier;
            self.had_red_verifier = false;
            self.pivot_awarded_for_red = false;

            let (bounty_tag, gained) = if recovered {
                self.snap.recoveries = self.snap.recoveries.saturating_add(1);
                let g = self
                    .unlock_bounty(Bounty::CleanRecovery)
                    .unwrap_or_else(|| self.award_scaled(45));
                ("CLEAN_RECOVERY", g)
            } else if let Some(g) = self.unlock_bounty(Bounty::VerifiedGreen) {
                ("VERIFIED_GREEN", g)
            } else {
                ("VERIFIED", self.award_scaled(30))
            };

            let should_announce =
                recovered || bounty_tag == "VERIFIED_GREEN" || (tier_up && self.snap.tier >= MomentumTier::LockedIn);
            if should_announce {
                self.last_announced_tier = self.snap.tier;
                if reward_feedback_enabled() {
                    return Some(format!(
                        "[momentum] {} {} (streak {} · {} · +{gained} XP → {} XP) · bounty {bounty_tag} — verify final edge cases/artifacts for CLEAN_SHIP (+100 XP).",
                        self.snap.tier.glyph(),
                        self.snap.tier.label(),
                        self.snap.streak,
                        self.snap.tier.multiplier_text(),
                        self.snap.xp
                    ));
                }
            }
            None
        } else {
            self.had_red_verifier = true;
            self.pivot_awarded_for_red = false;
            self.record_failure()
        }
    }

    /// Record a frontier score breakthrough or accepted submission.
    pub fn observe_breakthrough(&mut self, detail: &str) -> Option<String> {
        self.bump_streak(3);
        let gained = self
            .unlock_bounty(Bounty::FrontierBreakthrough)
            .unwrap_or_else(|| self.award_scaled(100));
        self.snap.breakthrough_seq = self.snap.breakthrough_seq.saturating_add(1);
        self.last_announced_tier = self.snap.tier;
        if reward_feedback_enabled() {
            Some(format!(
                "[momentum] {} FRONTIER_BREAKTHROUGH (+{gained} XP → {} XP · {} streak {}) — {detail}",
                self.snap.tier.glyph(),
                self.snap.xp,
                self.snap.tier.label(),
                self.snap.streak
            ))
        } else {
            None
        }
    }

    /// Award the `CLEAN_SHIP` bounty when a turn completes cleanly with verified state.
    pub fn observe_clean_ship(&mut self) -> bool {
        self.unlock_bounty(Bounty::CleanShip).is_some()
    }

    fn record_failure(&mut self) -> Option<String> {
        self.snap.consecutive_failures = self.snap.consecutive_failures.saturating_add(1);
        if self.snap.consecutive_failures >= 2 {
            let had_streak = self.snap.streak > 0;
            self.snap.streak = 0;
            self.snap.tier = MomentumTier::Cold;
            self.snap.combo_broken = true;
            self.last_announced_tier = MomentumTier::Cold;
            if !self.break_cue_emitted {
                self.break_cue_emitted = true;
                if reward_feedback_enabled() {
                    let prefix = if had_streak {
                        "STREAK RESET"
                    } else {
                        "HEAT WARNING"
                    };
                    return Some(format!(
                        "[momentum] {prefix} ({} consecutive failures) — earn FAST_PIVOT (+35 XP): stop retrying the same call, isolate the smallest failing assertion or path, and change mechanism.",
                        self.snap.consecutive_failures
                    ));
                }
            }
        }
        None
    }

    /// Compact one-shot pre-closeout nudge when mutations happened after the
    /// last verification check (or no verification ran at all).
    pub fn clean_ship_gate_message(&self) -> String {
        if reward_feedback_enabled() {
            format!(
                "[clean-ship-gate] Answer withheld once before closeout (current momentum: {} {} · {} XP): \
                 workspace mutations have not been verified since the last edit. \
                 Before concluding, run ONE fast end-to-end verification check confirming: \
                 (1) every required deliverable file exists at its exact target path with the right file type (not a directory/empty file), \
                 (2) any background server/daemon/service answers live after detaching, and \
                 (3) the primary test/output assertions pass cleanly — then claim CLEAN_SHIP (+100 XP).",
                self.snap.tier.glyph(),
                self.snap.tier.label(),
                self.snap.xp
            )
        } else {
            "[clean-ship-gate] Answer withheld once before closeout: \
             workspace mutations have not been verified since the last edit. \
             Before concluding, run ONE fast end-to-end verification check confirming: \
             (1) every required deliverable file exists at its exact target path with the right file type (not a directory/empty file), \
             (2) any background server/daemon/service answers live after detaching, and \
             (3) the primary test/output assertions pass cleanly."
                .to_string()
        }
    }
}
