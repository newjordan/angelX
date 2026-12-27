//! Domain-agnostic hunting and search-wheel engine distilled from the OpenRSI
//! harness competition (v18–v18.5 repeating 3-stance wheel, multi-factor
//! lagging/regression detection, competitive Pareto frontier & cross-lane
//! unfused-win detection, orthogonal lane charters, and 4-stage clean-slate
//! structural recovery).
//!
//! Pure deterministic logic over measured evaluation series or recorded
//! Labyrinth `angel_measurement` / `angel_submission` nodes.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Objective optimization direction for both the primary score and component metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    #[default]
    Lower,
    Higher,
}

impl Direction {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lower" | "min" | "minimize" => Some(Self::Lower),
            "higher" | "max" | "maximize" => Some(Self::Higher),
            _ => None,
        }
    }

    pub(crate) fn is_better(self, candidate: f64, incumbent: f64) -> bool {
        match self {
            Self::Lower => candidate < incumbent,
            Self::Higher => candidate > incumbent,
        }
    }

    /// Ratio >= 1.0 when `candidate` is worse than `best`; < 1.0 when better.
    pub(crate) fn ratio_to_best(self, candidate: f64, best: f64) -> Option<f64> {
        if !candidate.is_finite() || !best.is_finite() || candidate <= 0.0 || best <= 0.0 {
            return None;
        }
        Some(match self {
            Self::Lower => candidate / best,
            Self::Higher => best / candidate,
        })
    }

    /// Signed fractional improvement from `start` to `end` (> 0 means improved).
    pub(crate) fn relative_gain(self, start: f64, end: f64) -> Option<f64> {
        if !start.is_finite() || !end.is_finite() || start == 0.0 {
            return None;
        }
        let denom = start.abs();
        Some(match self {
            Self::Lower => (start - end) / denom,
            Self::Higher => (end - start) / denom,
        })
    }
}

/// Three complementary stances of the repeating research search wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum WheelStance {
    BigLeapArchitect = 1,
    ParetoCompounder = 2,
    SoloReplayFinisher = 3,
}

impl WheelStance {
    pub(crate) fn from_num(n: u8) -> Self {
        match n {
            2 => Self::ParetoCompounder,
            3 => Self::SoloReplayFinisher,
            _ => Self::BigLeapArchitect,
        }
    }

    pub(crate) fn num(self) -> u8 {
        self as u8
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::BigLeapArchitect => "BIG_LEAP_ARCHITECT",
            Self::ParetoCompounder => "PARETO_COMPOUNDER",
            Self::SoloReplayFinisher => "SOLO_REPLAY_FINISHER",
        }
    }

    pub(crate) fn min_bank_gain_pct(self) -> f64 {
        match self {
            Self::BigLeapArchitect => 1.5,
            Self::ParetoCompounder | Self::SoloReplayFinisher => 0.2,
        }
    }
}

/// One verified/measured evaluation point in chronological order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct EvalPoint {
    pub(crate) id: String,
    pub(crate) score: f64,
    #[serde(default)]
    pub(crate) components: BTreeMap<String, f64>,
    #[serde(default)]
    pub(crate) idea: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) elapsed_ms: Option<u64>,
    #[serde(default = "default_passed")]
    pub(crate) passed: bool,
}

fn default_passed() -> bool {
    true
}

/// Pacing and Pareto thresholds for the repeating search wheel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WheelConfig {
    pub(crate) cycle_secs: f64,
    pub(crate) s1_end_secs: f64,
    pub(crate) s2_end_secs: f64,
    pub(crate) s2_left_pct: f64,
    pub(crate) s3_left_pct: f64,
    pub(crate) solo_final_reqs: u32,
    pub(crate) pareto_live_ratio: f64,
    pub(crate) unfused_ratio_slack: f64,
    pub(crate) stagnant_gain_floor: f64,
    pub(crate) regression_ratio_threshold: f64,
    pub(crate) big_leap_plateau_threshold: f64,
}

impl Default for WheelConfig {
    fn default() -> Self {
        Self {
            cycle_secs: 10_800.0,
            s1_end_secs: 3_600.0,
            s2_end_secs: 7_200.0,
            s2_left_pct: 0.65,
            s3_left_pct: 0.22,
            solo_final_reqs: 115,
            pareto_live_ratio: 1.06,
            unfused_ratio_slack: 0.02,
            stagnant_gain_floor: 0.01,
            regression_ratio_threshold: 0.02,
            big_leap_plateau_threshold: 0.015,
        }
    }
}

impl WheelConfig {
    fn normalized(self) -> Self {
        let cycle_secs = self.cycle_secs.max(900.0);
        let s1_end_secs = self.s1_end_secs.clamp(300.0, cycle_secs - 300.0);
        let s2_end_secs = self
            .s2_end_secs
            .clamp(s1_end_secs + 300.0, cycle_secs - 180.0);
        Self {
            cycle_secs,
            s1_end_secs,
            s2_end_secs,
            s2_left_pct: self.s2_left_pct.clamp(0.05, 0.95),
            s3_left_pct: self.s3_left_pct.clamp(0.02, 0.50),
            solo_final_reqs: self.solo_final_reqs.max(10),
            pareto_live_ratio: self.pareto_live_ratio.clamp(1.0, 2.0),
            unfused_ratio_slack: self.unfused_ratio_slack.clamp(0.0, 0.25),
            stagnant_gain_floor: self.stagnant_gain_floor.clamp(0.001, 0.25),
            regression_ratio_threshold: self.regression_ratio_threshold.clamp(0.005, 0.50),
            big_leap_plateau_threshold: self.big_leap_plateau_threshold.clamp(0.002, 0.25),
        }
    }
}

/// Caller-supplied runtime state for a hunt / search-wheel query.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct WheelQuery {
    pub(crate) direction: Option<Direction>,
    pub(crate) lane: Option<usize>,
    pub(crate) elapsed_secs: Option<f64>,
    pub(crate) rem_secs: Option<f64>,
    pub(crate) budget_left_pct: Option<f64>,
    pub(crate) req_left_pct: Option<f64>,
    pub(crate) req_left: Option<u32>,
    pub(crate) start_stance: Option<u8>,
    pub(crate) recovery_stage: Option<u8>,
    pub(crate) clean_slate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LaggingFactor {
    pub(crate) component: String,
    pub(crate) kind: String,
    pub(crate) current: f64,
    pub(crate) reference: f64,
    pub(crate) pct_delta: f64,
    pub(crate) summary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ParetoRecord {
    pub(crate) component: String,
    pub(crate) eval_id: String,
    pub(crate) value: f64,
    pub(crate) score: f64,
    pub(crate) ratio_to_best: f64,
    pub(crate) idea: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct UnfusedParetoWin {
    pub(crate) component: String,
    pub(crate) eval_id: String,
    pub(crate) value: f64,
    pub(crate) best_value: f64,
    pub(crate) gain_pct: f64,
    pub(crate) score: f64,
    pub(crate) ratio_to_best: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence_sha256: Option<String>,
    pub(crate) summary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WheelDecision {
    pub(crate) cycle: u32,
    pub(crate) stance: u8,
    pub(crate) stance_name: String,
    pub(crate) min_bank_gain_pct: f64,
    pub(crate) elapsed_secs: f64,
    pub(crate) cycle_pos_secs: f64,
    pub(crate) secs_to_next: f64,
    pub(crate) secs_to_rollover: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) left_pct: Option<f64>,
    pub(crate) is_finite_last_cycle: bool,
    pub(crate) early_plateau_promoted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct HuntReport {
    pub(crate) schema: u32,
    pub(crate) direction: Direction,
    pub(crate) evaluations_total: usize,
    pub(crate) valid_evaluations: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) best: Option<EvalPoint>,
    pub(crate) wheel: WheelDecision,
    pub(crate) lagging_factors: Vec<LaggingFactor>,
    pub(crate) pareto_frontier: Vec<ParetoRecord>,
    pub(crate) unfused_pareto: Vec<UnfusedParetoWin>,
    pub(crate) lane: usize,
    pub(crate) lane_charter: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) recovery_directive: Option<String>,
}

/// Detect multi-component metric factors that stagnated (< 1% over 3 competitive evals)
/// or regressed (> 2% vs earlier competitive best).
pub(crate) fn find_lagging_factors(
    valid: &[&EvalPoint],
    direction: Direction,
    best_score: Option<f64>,
    config: WheelConfig,
) -> Vec<LaggingFactor> {
    let cfg = config.normalized();
    if valid.len() < 3 {
        return Vec::new();
    }
    let comp_rows: Vec<&EvalPoint> =
        if let Some(best) = best_score.filter(|b| b.is_finite() && *b > 0.0) {
            let filtered: Vec<&EvalPoint> = valid
                .iter()
                .copied()
                .filter(|row| {
                    direction
                        .ratio_to_best(row.score, best)
                        .is_some_and(|ratio| ratio <= cfg.pareto_live_ratio)
                })
                .collect();
            if filtered.is_empty() {
                valid.to_vec()
            } else {
                filtered
            }
        } else {
            valid.to_vec()
        };

    let recent: &[&EvalPoint] = if comp_rows.len() >= 3 {
        &comp_rows[comp_rows.len() - 3..]
    } else {
        &valid[valid.len() - 3..]
    };

    let latest_comps = &recent[recent.len() - 1].components;
    if latest_comps.len() < 2 {
        return Vec::new();
    }

    let mut lagging = Vec::new();
    for key in latest_comps.keys() {
        let rvals: Vec<f64> = recent
            .iter()
            .filter_map(|row| row.components.get(key).copied())
            .filter(|v| v.is_finite())
            .collect();
        let all_vals: Vec<f64> = comp_rows
            .iter()
            .filter_map(|row| row.components.get(key).copied())
            .filter(|v| v.is_finite())
            .collect();
        if rvals.len() < 3 || rvals[0] == 0.0 || all_vals.is_empty() {
            continue;
        }
        let cur = *rvals.last().unwrap();
        let best_seen = all_vals.iter().copied().fold(all_vals[0], |acc, v| {
            if direction.is_better(v, acc) { v } else { acc }
        });
        let Some(net_gain) = direction.relative_gain(rvals[0], cur) else {
            continue;
        };
        let regressed = if best_seen > 0.0 {
            match direction {
                Direction::Lower => cur > best_seen * (1.0 + cfg.regression_ratio_threshold),
                Direction::Higher => cur < best_seen * (1.0 - cfg.regression_ratio_threshold),
            }
        } else {
            false
        };
        if regressed {
            let pct = ((cur - best_seen).abs() / best_seen.abs()) * 100.0;
            lagging.push(LaggingFactor {
                component: key.clone(),
                kind: "regressed".into(),
                current: cur,
                reference: best_seen,
                pct_delta: -pct,
                summary: format!(
                    "{key} (now {cur:.4}, regressed {pct:.1}% vs competitive best {best_seen:.4})"
                ),
            });
        } else if net_gain < cfg.stagnant_gain_floor {
            let pct = net_gain * 100.0;
            lagging.push(LaggingFactor {
                component: key.clone(),
                kind: "stagnant".into(),
                current: cur,
                reference: rvals[0],
                pct_delta: pct,
                summary: format!("{key} (~{cur:.4}, net gain {pct:.2}% over 3 evals)"),
            });
        }
    }
    lagging
}

/// Build the competitive per-component Pareto frontier (`<= pareto_live_ratio` of global best)
/// and identify any unfused component records that strictly beat the current global champion.
pub(crate) fn compute_pareto(
    valid: &[&EvalPoint],
    best: Option<&EvalPoint>,
    direction: Direction,
    config: WheelConfig,
) -> (Vec<ParetoRecord>, Vec<UnfusedParetoWin>) {
    let cfg = config.normalized();
    let Some(best) = best else {
        return (Vec::new(), Vec::new());
    };
    if !best.score.is_finite() || best.score <= 0.0 {
        return (Vec::new(), Vec::new());
    }

    let mut frontier: BTreeMap<String, ParetoRecord> = BTreeMap::new();
    for row in valid {
        let Some(ratio) = direction.ratio_to_best(row.score, best.score) else {
            continue;
        };
        if ratio > cfg.pareto_live_ratio {
            continue;
        }
        for (comp, &val) in &row.components {
            if !val.is_finite() || val <= 0.0 {
                continue;
            }
            let replace = frontier
                .get(comp)
                .is_none_or(|incumbent| direction.is_better(val, incumbent.value));
            if replace {
                frontier.insert(
                    comp.clone(),
                    ParetoRecord {
                        component: comp.clone(),
                        eval_id: row.id.clone(),
                        value: val,
                        score: row.score,
                        ratio_to_best: ratio,
                        idea: row.idea.clone(),
                        evidence_sha256: row.evidence_sha256.clone(),
                    },
                );
            }
        }
    }

    let mut unfused = Vec::new();
    let unfused_cap = cfg.pareto_live_ratio + cfg.unfused_ratio_slack;
    for record in frontier.values() {
        if record.ratio_to_best > unfused_cap {
            continue;
        }
        let Some(&best_val) = best.components.get(&record.component) else {
            continue;
        };
        if !best_val.is_finite() || best_val <= 0.0 {
            continue;
        }
        if direction.is_better(record.value, best_val) {
            let gain_pct = ((best_val - record.value).abs() / best_val.abs()) * 100.0;
            unfused.push(UnfusedParetoWin {
                component: record.component.clone(),
                eval_id: record.eval_id.clone(),
                value: record.value,
                best_value: best_val,
                gain_pct,
                score: record.score,
                ratio_to_best: record.ratio_to_best,
                evidence_sha256: record.evidence_sha256.clone(),
                summary: format!(
                    "{}={:.4} (eval {}, {:.2}% better than champion {:.4})",
                    record.component, record.value, record.eval_id, gain_pct, best_val
                ),
            });
        }
    }

    (frontier.into_values().collect(), unfused)
}

fn best_series(valid: &[&EvalPoint], direction: Direction) -> Vec<f64> {
    let mut series = Vec::new();
    let mut running_best: Option<f64> = None;
    for row in valid {
        if !row.score.is_finite() {
            continue;
        }
        let improved = running_best.is_none_or(|b| direction.is_better(row.score, b));
        if improved {
            running_best = Some(row.score);
            series.push(row.score);
        }
    }
    series
}

fn plateau_early_s2(
    valid: &[&EvalPoint],
    lagging: &[LaggingFactor],
    direction: Direction,
    elapsed_in_cycle: f64,
    left_pct: Option<f64>,
    config: WheelConfig,
) -> bool {
    let cfg = config.normalized();
    let spent_pct = left_pct.map_or(0.0, |p| (1.0 - p).clamp(0.0, 1.0));
    let mature_secs = (cfg.s1_end_secs * 0.75).min(2_700.0);
    if elapsed_in_cycle < mature_secs && spent_pct < 0.25 {
        return false;
    }
    if valid.len() < 5 {
        return false;
    }
    let bseries = best_series(valid, direction);
    if bseries.len() >= 4 {
        let n = bseries.len();
        let deltas = [
            direction.relative_gain(bseries[n - 4], bseries[n - 3]),
            direction.relative_gain(bseries[n - 3], bseries[n - 2]),
            direction.relative_gain(bseries[n - 2], bseries[n - 1]),
        ];
        if deltas
            .into_iter()
            .all(|d| d.is_some_and(|g| g.abs() < cfg.big_leap_plateau_threshold))
        {
            return true;
        }
    }
    !lagging.is_empty()
}

/// Compute the active repeating 3-stance wheel decision paced by budget, request
/// quota, plateau telemetry, and elapsed wall clock.
pub(crate) fn decide_wheel(
    has_best: bool,
    valid: &[&EvalPoint],
    lagging: &[LaggingFactor],
    direction: Direction,
    query: &WheelQuery,
    config: WheelConfig,
) -> WheelDecision {
    let cfg = config.normalized();
    let elapsed_secs = query.elapsed_secs.unwrap_or(0.0).max(0.0);
    let cycle_idx = (elapsed_secs / cfg.cycle_secs).floor() as u32;
    let pos_secs = elapsed_secs % cfg.cycle_secs;

    let mut pcts = Vec::with_capacity(2);
    if let Some(p) = query.budget_left_pct.filter(|v| v.is_finite()) {
        pcts.push(p.clamp(0.0, 1.0));
    }
    if let Some(p) = query.req_left_pct.filter(|v| v.is_finite()) {
        pcts.push(p.clamp(0.0, 1.0));
    }
    let left_pct = pcts.into_iter().reduce(f64::min);
    let has_finite_cap = left_pct.is_some() || query.req_left.is_some();

    let is_single_cycle_run = cycle_idx == 0
        && has_finite_cap
        && query
            .rem_secs
            .is_none_or(|rem| rem <= (cfg.cycle_secs - pos_secs) + 300.0);
    let req_endgame = query.req_left.is_some_and(|rem| rem <= cfg.solo_final_reqs);
    let is_final_budget_endgame =
        has_finite_cap && (left_pct.is_some_and(|p| p <= cfg.s3_left_pct) || req_endgame);

    let start_stance = query.start_stance.unwrap_or(1).clamp(1, 3);
    let mut early_plateau_promoted = false;

    let (stance, secs_to_next) =
        if start_stance >= 3 || pos_secs >= cfg.s2_end_secs || is_final_budget_endgame {
            (
                WheelStance::SoloReplayFinisher,
                (cfg.cycle_secs - pos_secs).max(0.0),
            )
        } else {
            let time_s2 = pos_secs >= cfg.s1_end_secs;
            let budget_s2 = is_single_cycle_run && left_pct.is_some_and(|p| p <= cfg.s2_left_pct);
            let plateau_s2 = has_best
                && cycle_idx == 0
                && !time_s2
                && !budget_s2
                && start_stance < 2
                && plateau_early_s2(valid, lagging, direction, pos_secs, left_pct, cfg);
            if start_stance >= 2 || time_s2 || budget_s2 || plateau_s2 {
                early_plateau_promoted = plateau_s2;
                (
                    WheelStance::ParetoCompounder,
                    (cfg.s2_end_secs - pos_secs).max(0.0),
                )
            } else {
                (
                    WheelStance::BigLeapArchitect,
                    (cfg.s1_end_secs - pos_secs).max(0.0),
                )
            }
        };

    WheelDecision {
        cycle: cycle_idx + 1,
        stance: stance.num(),
        stance_name: stance.name().into(),
        min_bank_gain_pct: stance.min_bank_gain_pct(),
        elapsed_secs,
        cycle_pos_secs: pos_secs,
        secs_to_next,
        secs_to_rollover: (cfg.cycle_secs - pos_secs).max(0.0),
        left_pct,
        is_finite_last_cycle: is_single_cycle_run || is_final_budget_endgame,
        early_plateau_promoted,
    }
}

/// Orthogonal multi-worker lane charter for `(stance, cycle, lane, has_best)`.
pub(crate) fn lane_charter(stance: WheelStance, cycle: u32, lane: usize, has_best: bool) -> String {
    let slot = ((lane.saturating_sub(1)) % 3) + 1;
    match stance {
        WheelStance::SoloReplayFinisher => format!(
            "STANCE 3 (SOLO REPLAY FINISHER, Cycle #{cycle}): Auxiliary lanes stand down cleanly; \
             run solo with continuous reasoning replay on the synced global best. First inspect \
             unfused competitive Pareto component records and combine any compatible win; then \
             profile the single highest-leverage remaining bottleneck (preferring any stagnant \
             component), verify locally, and bank every strict verified frontier improvement."
        ),
        WheelStance::ParetoCompounder => match slot {
            1 => "STANCE 2 (PARETO COMPOUNDER) - LANE 1 (COUPLED / SECONDARY COMPONENT FOCUS): \
                  Target the architectural constraint limiting secondary or coupled components \
                  without regressing overall score. Compile and benchmark real code promptly, \
                  bank every strict verified frontier gain, and record competitive component \
                  records for cross-lane fusion."
                .into(),
            2 => "STANCE 2 (PARETO COMPOUNDER) - LANE 2 (PRIMARY BOTTLENECK FOCUS): \
                  Profile exact per-module cost shares promptly, then attack the single largest \
                  contributor to the primary metric with algorithmic or implementation upgrades \
                  while preserving secondary components. Bank every strict verified frontier win \
                  and sync whenever sibling lanes raise the global champion."
                .into(),
            _ => "STANCE 2 (PARETO COMPOUNDER) - LANE 3 (CROSS-LANE SYNTHESIZER & SECONDARY MODULES): \
                  Combine orthogonal competitive Pareto records from sibling lanes onto the global \
                  champion whenever unfused component wins exist; between fusions, optimize \
                  secondary subsystems and bank strict verified frontier wins promptly."
                .into(),
        },
        WheelStance::BigLeapArchitect if cycle > 1 && has_best => match slot {
            1 => format!(
                "CYCLE #{cycle} STANCE 1 (BIG-LEAP ARCHITECT) - REPRESENTATION & STRUCTURE RESET: \
                 Step back from Cycle #{}'s local optimum and prototype a high-leverage structural \
                 or representational upgrade while still banking any strict verified frontier win immediately.",
                cycle - 1
            ),
            2 => format!(
                "CYCLE #{cycle} STANCE 1 (BIG-LEAP ARCHITECT) - CORE ALGORITHM RESET: \
                 Re-audit the full verifier contract and costliest core module of the synced \
                 champion and prototype a stronger algorithmic replacement; bank any strict verified \
                 frontier win immediately."
            ),
            _ => format!(
                "CYCLE #{cycle} STANCE 1 (BIG-LEAP ARCHITECT) - TRADEOFF & SUBSYSTEM RESET: \
                 Analyze tradeoffs across all metric components of the synced champion and \
                 prototype a distinct operating point or subsystem redesign; bank any strict \
                 verified frontier win immediately."
            ),
        },
        WheelStance::BigLeapArchitect if has_best => match slot {
            1 => "STANCE 1 (BIG-LEAP ARCHITECT) - STRUCTURAL CONSTRAINT LANE: \
                  Verify the champion is not missing any valid lower-cost operation permitted by \
                  the verifier contract, attack the dominant bottleneck limiting coupled \
                  components, and bank any strict verified frontier win immediately."
                .into(),
            2 => "STANCE 1 (BIG-LEAP ARCHITECT) - CORE ALGORITHM LANE: \
                  Profile where the dominant cost sits and upgrade or redesign the costliest core \
                  algorithm using every operation permitted by the actual verifier contract; bank \
                  any strict verified frontier win immediately."
                .into(),
            _ => "STANCE 1 (BIG-LEAP ARCHITECT) - SUBSYSTEM & SYNTHESIS LANE: \
                  Combine orthogonal structural wins across lanes whenever available, otherwise \
                  upgrade the costliest secondary subsystem, and bank any strict verified frontier \
                  win immediately."
                .into(),
        },
        WheelStance::BigLeapArchitect => match slot {
            1 => "OPENING ANCHOR LANE (FULL-INTERFACE STRONGEST KNOWN APPROACH): \
                  Audit every operation permitted and scored by the verifier contract without \
                  self-imposed purity restrictions, ground v1 in the strongest known approach, \
                  verify locally against independent references, and establish a strong baseline promptly."
                .into(),
            2 => "OPENING ALTERNATIVE-FAMILY LANE (DISTINCT HIGH-CEILING ARCHITECTURE / TIGHT FOOTPRINT): \
                  Build a second complete, locally verified candidate from a genuinely distinct \
                  algorithm family or tighter footprint operating point using the full valid \
                  verifier operation set; sync and port wins if another lane lands a stronger champion."
                .into(),
            _ => "OPENING MODULAR SUBSYSTEM & SYNTHESIS LANE: \
                  Audit the cost model and build unit-tested standalone modules using all valid \
                  lower-cost operations; as soon as a verified baseline lands, sync to global best, \
                  integrate your verified modules, test locally, and submit."
                .into(),
        },
    }
}

/// Four-stage rotating structural recovery sprint when progress plateaus.
pub(crate) fn recovery_directive(
    stage: u8,
    cycle: u32,
    clean_slate: bool,
    lagging: &[LaggingFactor],
) -> String {
    let slot = ((stage.saturating_sub(1)) % 4) + 1;
    let stagnant_note = if lagging.is_empty() {
        String::new()
    } else {
        let joined = lagging
            .iter()
            .map(|f| f.summary.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            " Measured stagnant or regressed component(s): {joined} — prioritize a structural \
             improvement on these component(s) while preserving other gains."
        )
    };
    let angle = match slot {
        1 => format!(
            "Decompose every metric component and measure exact per-subsystem cost share. Treat \
             any prior unverified 'floor reached' or 'too complex' note as an untested hypothesis, \
             check for unused verifier-permitted operations, and prototype the strongest upgrade locally.{stagnant_note}"
        ),
        2 => format!(
            "Clean-slate representation and structure redesign: inspect the champion, raw verifier \
             contract, and reference methods fresh, identify the dominant representational bottleneck, \
             and verify a concrete redesign against an independent local reference.{stagnant_note}"
        ),
        3 => {
            "Clean-slate core algorithm replacement: re-audit the full verifier contract, scoring \
              implementation, and alternative algorithm families, then build and locally verify a \
              replacement of the costliest core module."
                .into()
        }
        _ => format!(
            "Clean-slate tradeoff rethink: analyze interactions across all coupled metric components \
             and prototype a different operating point or hybrid design verified locally end-to-end.{stagnant_note}"
        ),
    };
    let mode_label = if clean_slate {
        "Clean-slate structural sprint"
    } else {
        "Structural breakthrough sprint"
    };
    format!(
        "{mode_label} (stage {slot}, cycle {cycle}): Incremental progress slowed while runway \
         remains; best verified candidate is preserved so bold structural prototypes have only upside. \
         Focus: {angle}"
    )
}

/// Run the full search-wheel analysis over a chronological evaluation series.
pub(crate) fn analyze_series(
    series: &[EvalPoint],
    direction: Direction,
    query: &WheelQuery,
    config: WheelConfig,
) -> HuntReport {
    let valid: Vec<&EvalPoint> = series
        .iter()
        .filter(|row| row.passed && row.score.is_finite())
        .collect();
    let best: Option<&EvalPoint> = valid.iter().copied().fold(None, |acc, row| match acc {
        None => Some(row),
        Some(inc) if direction.is_better(row.score, inc.score) => Some(row),
        Some(inc) => Some(inc),
    });
    let best_score = best.map(|b| b.score);
    let lagging_factors = find_lagging_factors(&valid, direction, best_score, config);
    let (pareto_frontier, unfused_pareto) = compute_pareto(&valid, best, direction, config);
    let wheel = decide_wheel(
        best.is_some(),
        &valid,
        &lagging_factors,
        direction,
        query,
        config,
    );
    let stance = WheelStance::from_num(wheel.stance);
    let lane = query.lane.unwrap_or(1).max(1);
    let charter = lane_charter(stance, wheel.cycle, lane, best.is_some());
    let recovery = query
        .recovery_stage
        .filter(|&stage| stage > 0)
        .map(|stage| recovery_directive(stage, wheel.cycle, query.clean_slate, &lagging_factors))
        .or_else(|| {
            (!lagging_factors.is_empty())
                .then(|| recovery_directive(1, wheel.cycle, query.clean_slate, &lagging_factors))
        });

    HuntReport {
        schema: 1,
        direction,
        evaluations_total: series.len(),
        valid_evaluations: valid.len(),
        best: best.cloned(),
        wheel,
        lagging_factors,
        pareto_frontier,
        unfused_pareto,
        lane,
        lane_charter: charter,
        recovery_directive: recovery,
    }
}

fn is_metadata_numeric_key(key: &str) -> bool {
    matches!(
        key,
        "score"
            | "schema"
            | "exit_code"
            | "elapsed_ms"
            | "elapsed_s"
            | "timestamp"
            | "ts"
            | "seed"
            | "eval"
            | "eval_num"
            | "iteration"
            | "rank"
            | "version"
    )
}

fn collect_components(obj: &serde_json::Map<String, Value>, out: &mut BTreeMap<String, f64>) {
    for nested_key in [
        "components",
        "metrics",
        "factors",
        "official_metrics",
        "officialMetrics",
    ] {
        if let Some(sub) = obj.get(nested_key).and_then(Value::as_object) {
            for (k, v) in sub {
                if let Some(num) = v.as_f64().filter(|n| n.is_finite()) {
                    out.entry(k.clone()).or_insert(num);
                }
            }
        }
    }
    for (k, v) in obj {
        if is_metadata_numeric_key(k) {
            continue;
        }
        if let Some(num) = v.as_f64().filter(|n| n.is_finite()) {
            out.entry(k.clone()).or_insert(num);
        }
    }
}

fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut parts = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut digits = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() {
                    digits.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            if let Ok(n) = digits.parse::<u64>() {
                parts.push((1, n, String::new()));
            } else {
                parts.push((0, 0, digits));
            }
        } else {
            let mut text = String::new();
            while let Some(&ch) = chars.peek() {
                if !ch.is_ascii_digit() {
                    text.push(ch);
                    chars.next();
                } else {
                    break;
                }
            }
            parts.push((0, 0, text));
        }
    }
    parts
}

/// Extract chronological evaluation points and inferred objective direction from
/// Labyrinth map nodes (`angel_measurement` / `angel_submission`).
pub(crate) fn extract_eval_points(
    nodes: &[Value],
    task_root: Option<&str>,
) -> (Vec<EvalPoint>, Direction) {
    let mut keyed: Vec<(Option<u64>, Vec<(u8, u64, String)>, EvalPoint)> = Vec::new();
    let mut inferred_dir = Direction::Lower;
    let mut saw_dir = false;

    for node in nodes {
        if let Some(root) = task_root
            && node["angel_task"].as_str() != Some(root)
        {
            continue;
        }
        if let Some(measurement) = node.get("angel_measurement").and_then(Value::as_object) {
            let receipt = measurement
                .get("benchmark_receipt")
                .and_then(Value::as_object);
            if !saw_dir
                && let Some(dir) = receipt
                    .and_then(|r| r.get("direction"))
                    .and_then(Value::as_str)
                    .and_then(Direction::parse)
            {
                inferred_dir = dir;
                saw_dir = true;
            }
            let report = receipt
                .and_then(|r| r.get("report"))
                .and_then(Value::as_object);
            let score = report
                .and_then(|r| r.get("score"))
                .and_then(Value::as_f64)
                .or_else(|| measurement.get("score").and_then(Value::as_f64));
            if let Some(score) = score.filter(|s| s.is_finite()) {
                let mut components = BTreeMap::new();
                if let Some(r) = report {
                    collect_components(r, &mut components);
                }
                collect_components(measurement, &mut components);
                let id = measurement
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| node["id"].as_str())
                    .unwrap_or("eval")
                    .to_string();
                let idea = measurement
                    .get("idea")
                    .and_then(Value::as_str)
                    .or_else(|| node["title"].as_str())
                    .unwrap_or("")
                    .to_string();
                let evidence_sha256 = measurement
                    .get("evidence_sha256")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let elapsed_ms = receipt
                    .and_then(|r| r.get("elapsed_ms"))
                    .and_then(Value::as_u64);
                let passed = measurement
                    .get("passed")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let order_ts = measurement
                    .get("recorded_at_ms")
                    .and_then(Value::as_u64)
                    .or_else(|| {
                        receipt
                            .and_then(|r| r.get("recorded_at_ms"))
                            .and_then(Value::as_u64)
                    });
                let nk = natural_key(&id);
                keyed.push((
                    order_ts,
                    nk,
                    EvalPoint {
                        id,
                        score,
                        components,
                        idea,
                        evidence_sha256,
                        elapsed_ms,
                        passed,
                    },
                ));
            }
            continue;
        }

        if let Some(submission) = node.get("angel_submission").and_then(Value::as_object) {
            let score = submission.get("score").and_then(Value::as_f64).or_else(|| {
                submission
                    .get("score")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<f64>().ok())
            });
            if let Some(score) = score.filter(|s| s.is_finite()) {
                let mut components = BTreeMap::new();
                collect_components(submission, &mut components);
                let id = submission
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| node["id"].as_str())
                    .unwrap_or("submission")
                    .to_string();
                let status = submission
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let passed = !matches!(
                    status.to_ascii_lowercase().as_str(),
                    "rejected" | "failed" | "error" | "invalid"
                );
                let order_ts = submission.get("fetched_at_ms").and_then(Value::as_u64);
                let nk = natural_key(&id);
                keyed.push((
                    order_ts,
                    nk,
                    EvalPoint {
                        id,
                        score,
                        components,
                        idea: node["title"].as_str().unwrap_or("").to_string(),
                        evidence_sha256: None,
                        elapsed_ms: None,
                        passed,
                    },
                ));
            }
        }
    }

    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let points = keyed.into_iter().map(|(_, _, p)| p).collect();
    (points, inferred_dir)
}

/// Parse a numeric primary score and optional component metrics from verifier
/// stdout/JSON excerpts (e.g. `{"score": 880077970, "qubits": 1226, "toffoli": 717845}`,
/// `score: 1.325439`, or `score=189179910560`).
pub(crate) fn parse_score_and_components(excerpt: &str) -> (Option<f64>, BTreeMap<String, f64>) {
    let mut best_score: Option<f64> = None;
    let mut components = BTreeMap::new();

    // 1. Scan JSON objects embedded in lines or full excerpt (last score wins).
    for line in std::iter::once(excerpt).chain(excerpt.lines()) {
        let trimmed = line.trim();
        let Some(start) = trimmed.find('{') else {
            continue;
        };
        let Some(end) = trimmed.rfind('}') else {
            continue;
        };
        if end <= start {
            continue;
        }
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
            if let Some(s) = obj
                .get("score")
                .and_then(Value::as_f64)
                .or_else(|| {
                    obj.get("score")
                        .and_then(Value::as_str)
                        .and_then(|raw| raw.replace(',', "").parse::<f64>().ok())
                })
                .filter(|v| v.is_finite())
            {
                best_score = Some(s);
            }
            collect_components(&obj, &mut components);
        }
    }

    // 2. Scan plain `key: value` / `key = value` tokens when JSON lacked a score
    //    or for additional named components.
    for line in excerpt.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for sep in [':', '='] {
            let Some((raw_k, raw_v)) = trimmed.split_once(sep) else {
                continue;
            };
            let key = raw_k
                .trim()
                .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .to_ascii_lowercase();
            if key.is_empty() || key.len() > 32 {
                continue;
            }
            let num_token = raw_v
                .trim()
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '}'))
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | '['));
            let cleaned = num_token.replace(',', "");
            let Ok(val) = cleaned.parse::<f64>() else {
                continue;
            };
            if !val.is_finite() {
                continue;
            }
            if matches!(
                key.as_str(),
                "score" | "final_score" | "composite" | "metric"
            ) || (best_score.is_none() && lower.starts_with("score"))
            {
                best_score = Some(val);
            } else if !is_metadata_numeric_key(&key)
                && matches!(
                    key.as_str(),
                    "qubits"
                        | "peak_qubits"
                        | "toffoli"
                        | "avg_toffoli"
                        | "signaturebytes"
                        | "signature_bytes"
                        | "algorithmbytes"
                        | "algorithm_bytes"
                        | "verificationcycles"
                        | "verification_cycles"
                        | "decode_ms"
                        | "prefill_ms"
                        | "tps"
                        | "tok_s"
                        | "latency_ms"
                )
            {
                components.entry(key).or_insert(val);
            }
            break;
        }
    }

    (best_score, components)
}

/// Three-phase repeating solving rhythm distilled from OpenRSI for ordinary
/// (non-podrace) autonomous builder loops — zero model switches and zero extra
/// spend, purely pacing each 6-iteration cycle through macro leap -> compound
/// -> live verify & graduate so runs never fossilize in micro-tweak tunnels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuilderPhase {
    BigLeapArchitect = 1,
    BuildAndCompound = 2,
    VerifyShipGraduate = 3,
}

impl BuilderPhase {
    pub(crate) fn for_iteration(iteration: usize) -> (usize, usize, Self) {
        const CYCLE_LEN: usize = 6;
        let cycle = (iteration / CYCLE_LEN) + 1;
        let pos = (iteration % CYCLE_LEN) + 1;
        let phase = match pos {
            1 | 2 => Self::BigLeapArchitect,
            3 | 4 => Self::BuildAndCompound,
            _ => Self::VerifyShipGraduate,
        };
        (cycle, pos, phase)
    }

    pub(crate) fn num(self) -> u8 {
        self as u8
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::BigLeapArchitect => "BIG_LEAP / ARCHITECTURE",
            Self::BuildAndCompound => "BUILD & COMPOUND",
            Self::VerifyShipGraduate => "VERIFY, SHIP & GRADUATE",
        }
    }
}

/// Deterministic input to [`render_builder_solving_rhythm`] — pure local loop
/// counters, never triggers model or budget escalation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BuilderRhythmState {
    /// 0-based count of completed iterations (`next_iteration = iteration + 1`).
    pub(crate) iteration: usize,
    pub(crate) stale_count: usize,
    pub(crate) pivot: usize,
    pub(crate) stall_pivots: usize,
    pub(crate) tunnel_streak: usize,
    pub(crate) hold_streak: usize,
    pub(crate) tunnel_warn: usize,
    pub(crate) hold_warn: usize,
}

impl BuilderRhythmState {
    pub(crate) fn breakout_stage(self) -> Option<u8> {
        let triggered = (self.pivot > 0 && self.stale_count >= self.pivot)
            || self.stall_pivots > 0
            || (self.tunnel_warn > 0 && self.tunnel_streak >= self.tunnel_warn)
            || (self.hold_warn > 0 && self.hold_streak >= self.hold_warn);
        if !triggered {
            return None;
        }
        let step = self
            .stall_pivots
            .saturating_add(self.tunnel_streak)
            .saturating_add(self.hold_streak)
            .saturating_add(self.stale_count);
        Some(((step.saturating_sub(1)) % 4 + 1) as u8)
    }

    pub(crate) fn clean_slate_breakout(self) -> bool {
        self.stall_pivots > 0
            || (self.tunnel_warn > 0 && self.tunnel_streak >= self.tunnel_warn)
            || (self.hold_warn > 0 && self.hold_streak >= self.hold_warn)
    }
}

/// Four-stage rotating structural breakout directive for non-podrace loops
/// (OpenRSI `breakout.decompose -> breakout.repr -> breakout.core -> breakout.tradeoff`).
pub(crate) fn builder_breakout_directive(stage: u8, cycle: usize, clean_slate: bool) -> String {
    let slot = ((stage.saturating_sub(1)) % 4) + 1;
    let label = if clean_slate {
        "Clean-slate structural breakout"
    } else {
        "Structural breakout"
    };
    let focus = match slot {
        1 => {
            "DECOMPOSE & GAP AUDIT: Compare the real shipped target against the ORIGINAL operator goal, list which major deliverables are still UNSTARTED, treat prior 'too hard' or 'blocked' prose notes as untested hypotheses, and attack the single biggest unstarted gap directly."
        }
        2 => {
            "CLEAN-SLATE REDESIGN: Do NOT start by following the previous iteration's STATE.md/CHECKPOINT.md micro-next-step. Re-read the original operator goal and live target source fresh, drop all self-imposed out-of-spec prerequisites, and execute a clean structural redesign or jump directly to the next unstarted milestone."
        }
        3 => {
            "CORE SUBSYSTEM UPGRADE: Build or replace the next major core module/feature from first principles instead of patching micro-edges around an existing detail; verify it end-to-end in the live target."
        }
        _ => {
            "INTEGRATE, SHIP & GRADUATE: Merge any working unshipped modules into the live target, discard dead HOLD/scratch drafts, run real end-to-end verification, and graduate the milestone so the next cycle opens fresh."
        }
    };
    format!("{label} (stage {slot}/4 · Cycle #{cycle}): {focus}")
}

/// Render the compact OpenRSI-derived solving rhythm for ordinary (non-podrace,
/// non-deli) autonomous loops. Pure prompt pacing: zero model switches and zero
/// extra API calls.
pub(crate) fn render_builder_solving_rhythm(state: BuilderRhythmState) -> String {
    let (cycle, pos, phase) = BuilderPhase::for_iteration(state.iteration);
    let charter = match phase {
        BuilderPhase::BigLeapArchitect if cycle == 1 => {
            "Opening Anchor: audit the real target codebase, spec, and executable checks first without self-imposed out-of-spec restrictions; choose a high-ceiling architecture and land a working real-target baseline promptly instead of scratch prose."
        }
        BuilderPhase::BigLeapArchitect => {
            "Cycle Structural Reset: step back from the prior cycle's local optimum and narrow handoff next-steps; check which major operator deliverables remain UNSTARTED and land the next macro milestone or structural upgrade directly in target source."
        }
        BuilderPhase::BuildAndCompound => {
            "Build Forward & Compound: stack concrete modular upgrades directly onto the working target state, cap exploratory non-shipping side-branches at 1–2 iterations before integrating or discarding cleanly, and verify empirically in the real target."
        }
        BuilderPhase::VerifyShipGraduate => {
            "Verify, Ship & Graduate: run end-to-end live verification in the real target (build/test/render/runtime — never offline HOLD), audit the whole deliverable against the ORIGINAL operator goal, GRADUATE what works at the macro level, and name the NEXT UNSTARTED MACRO MILESTONE for the next cycle."
        }
    };
    let mut out = format!(
        "## Solving Rhythm (Cycle #{cycle} · Phase {}/3: {} · step {pos}/6)\n- {charter}",
        phase.num(),
        phase.name(),
    );
    if let Some(stage) = state.breakout_stage() {
        out.push_str(&format!(
            "\n- {}",
            builder_breakout_directive(stage, cycle, state.clean_slate_breakout())
        ));
    }
    out
}

/// Render a live Search-Wheel strategy directive for podrace / competition prompts.
pub(crate) fn render_podrace_directive(report: &HuntReport) -> String {
    let mut out = format!(
        "## Search Wheel (Cycle #{} · {} · next_leg_in ~{}m",
        report.wheel.cycle,
        report.wheel.stance_name,
        (report.wheel.secs_to_next / 60.0).round() as u64,
    );
    if report.wheel.early_plateau_promoted {
        out.push_str(" · plateau->S2");
    }
    if let Some(best) = &report.best {
        out.push_str(&format!(" · best={:.6}", best.score));
    }
    out.push_str(")\n");
    out.push_str(&format!("Lane {}: {}\n", report.lane, report.lane_charter));
    if !report.unfused_pareto.is_empty() {
        out.push_str("Unfused Pareto wins (fuse onto champion before exploring further):\n");
        for win in report.unfused_pareto.iter().take(4) {
            out.push_str(&format!("- {}\n", win.summary));
        }
    }
    if !report.lagging_factors.is_empty() {
        out.push_str("Lagging/regressed components:\n");
        for lag in report.lagging_factors.iter().take(4) {
            out.push_str(&format!("- {}\n", lag.summary));
        }
    }
    if let Some(recovery) = &report.recovery_directive {
        out.push_str(&format!("Recovery: {recovery}\n"));
    }
    out.trim_end().to_string()
}

/// Compact context alert emitted only when real multi-factor evaluations reveal
/// unfused competitive Pareto wins or lagging/regressed components.
pub(crate) fn context_signals(nodes: &[Value], task_root: Option<&str>) -> Option<Value> {
    let (points, direction) = extract_eval_points(nodes, task_root);
    if points.is_empty() {
        return None;
    }
    let report = analyze_series(
        &points,
        direction,
        &WheelQuery::default(),
        WheelConfig::default(),
    );
    if report.lagging_factors.is_empty() && report.unfused_pareto.is_empty() {
        return None;
    }
    Some(json!({
        "stance": report.wheel.stance_name,
        "valid_evaluations": report.valid_evaluations,
        "best_score": report.best.as_ref().map(|b| b.score),
        "lagging_factors": report.lagging_factors.iter().map(|f| &f.summary).collect::<Vec<_>>(),
        "unfused_pareto": report.unfused_pareto.iter().map(|u| &u.summary).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/labyrinth/search_wheel__tests.rs"]
mod tests;
