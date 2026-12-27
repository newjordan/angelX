//! The `/loop` controller: drive the full weight of the engine at a goal.
//!
//! Where [`deli`](crate::drive::deli) runs a bounded iteration loop *inside one turn*,
//! the loop controller drives **successive full agentic turns** toward a goal/task
//! until a stop condition — re-armed across UI frames from
//! [`App::advance`](crate::App::advance). Every iteration is a normal
//! [`run_turn`](crate::agent::harness::run_turn), so it inherits all the per-turn
//! guardrails (anti-spin, error breaker, no-progress, turn deadline, compaction)
//! for free, and can already reach the **local agent network** (delegate /
//! swarm-test tools) within the turn.
//!
//! What the controller adds on top — the "more robust than a default codex loop"
//! layer:
//! - **Operator-selected caps** (unbounded by default): max iterations,
//!   cumulative (estimated) tokens, and wall-clock deadline.
//! - **Stall → concrete next action**: reuses deli's dedup + pivot
//!   ([`crate::drive::iterate`]) while keeping the selected model, effort, and tier.
//!   Stalls and missing measurement/submission receipts steer another attempt;
//!   they do not pause the campaign or automatically buy a swarm/SOTA route.
//!   `/loop sota` remains an explicit operator-approved mode switch.
//! - **Deli method built in**: `/loop deli` drives each iteration through the
//!   [`DeliClub`] deep-think-over-time method, so a loop iteration is itself a
//!   bounded research loop — no `ANGEL_DRIVER=deli` needed.
//! - **Hybrid done-detection (LEVI / RLVR)**: the model may *propose* done
//!   (`LOOP_DONE`), but when the goal binds a verifiable command
//!   ([`crate::drive::goal::Goal::accept_cmd`]) that command is run off-thread and scored
//!   through the [`reinforce`](crate::drive::reinforce) verifiable reward
//!   ([`CompositeReward::code_health`]) — a dense, ground-truth RLVR signal, the
//!   same substrate as angel's LEVI runs — not a bare exit code or the model's word.
//!   A failed gate is memoized by its exact predicate/configuration and a
//!   cryptographic Git workspace fingerprint, so a later unchanged done claim
//!   replays bounded red evidence without paying for the same process again.
//! - **Session-scoped and crash-resumable**: state is snapshotted atomically
//!   (mirroring [`session`](crate::knowledge::session)); resuming that same cockpit session
//!   re-arms running/verifying loops under the existing task and budget gates.
//!   A second cockpit in the same workspace has an independent loop checkpoint
//!   and never inherits the first one's authority. Explicit pauses/stops remain
//!   parked; interrupted approval requests require operator action.
//!
//! The single-flight invariant is honored structurally: the controller only spawns
//! the next iteration when no turn / bg-job / pending I/O is in flight — the same
//! gate `submit` uses — so it can never double-spawn.
//!
//! Tunables (env, read at `start`): `ANGEL_LOOP_MAX_ITERS` (0 = no iteration cap),
//! `ANGEL_LOOP_DEADLINE_SECS` (0 = no time cap), `ANGEL_LOOP_TOKEN_BUDGET` (0 = no token cap),
//! `ANGEL_LOOP_STALL_STOP` (4), `ANGEL_LOOP_PIVOT` (2),
//! `ANGEL_LOOP_FIRST_CANDIDATE_ITERS` (3, podrace: steer measurement after this
//! many iterations without a verified measured candidate; 0 = off). Persisted to
//! `~/.angelX/loops/<workspace-key>--<session-key>.json` (override
//! `ANGEL_LOOP_FILE`).
//! `/loop podrace <task>` is the explicit competition profile: five days, no
//! iteration/token cap, outcome-action progress, and unattended stall recovery.

use crate::agent::approval::Decision;
use crate::agent::club::{ChatMsg, Club, is_sota_label, model_smartness};
use crate::agent::harness::book::{d45_iteration, er_loop, l_loops, ou_checkpoints, ow_ledgers};
use crate::agent::swarm::SwarmClub;
use crate::agent::turn::Thinking;
use crate::drive::deli::DeliClub;
use crate::drive::iterate::{EvidenceRegime, curated_prompt, finding_claim, normalize};
use crate::drive::loop_dialog::{LoopDialogAction, LoopLaunchDialog, LoopLaunchSettings};
use crate::drive::reinforce::{EvaluatorEvidence, Reward, RewardInput, TestReward};
use crate::platform::workspace_store::{angel_dir, angel_subdir, workspace_json_path_in};
use crate::ui::toolstrip::ToolStripSnapshot;
use crate::ui::transcript::{Message, Role};
use ratatui::{crossterm::event::KeyCode, layout::Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

mod brief;
mod evidence;
pub(crate) use evidence::loop_binary_identity;
mod recovery;
#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/recovery_tests.rs"]
mod recovery_tests;
use evidence::{
    anti_churn_pause_reason, apply_reply_with_tools, asks_wrap_up, attach_measurement_results,
    break_fake_momentum, budget_tripped, clip_diff_stat, est_tokens, observe_candidate_code_change,
    observe_workspace_change, register_costly_actions, register_filtered_outcome_actions,
    register_verified_outcome_actions, says_done, stall_limit_reached,
    steer_flags_avoidance_or_micro_tweaks,
};

// Source cartridges' roundtrip checks use the stable loop accounting surface.
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use evidence::{
    apply_reply, observe_workspace_change as observe_workspace_change_for_test,
    reconcile_submission_results,
};
pub(crate) use recovery::ExperimentPending;
mod watchdog;
pub(crate) use watchdog::LoopWatch;
pub use watchdog::WatchdogRecord;

const DEFAULT_LOOP_MAX_ITERS: usize = 0;
const DEFAULT_LOOP_DEADLINE_SECS: u64 = 0;
const DEFAULT_LOOP_TOKEN_BUDGET: usize = 0;
const DEFAULT_LOOP_STALL_STOP: usize = 4;
const DEFAULT_LOOP_PIVOT: usize = 2;
const DEFAULT_LOOP_FIRST_CANDIDATE_ITERS: usize = 3;
/// Podrace: iterations after the first measured candidate before a missing
/// submission is overdue; twice this reinforces the next-action directive.
const DEFAULT_LOOP_FIRST_SUBMISSION_ITERS: usize = 4;
/// Podrace: wall-clock seconds since loop start or the last live submission
/// before a missing submission is overdue even when `measured_candidates == 0`
/// (remote-scored or cross-host tracks where local `run` never fires; `0` = off).
const DEFAULT_LOOP_SUBMISSION_SLA_SECS: u64 = 2_700;
/// Podrace: completed `submit --dry-run` invocations without a live submission
/// before firing an immediate submit-or-abandon directive (`0` = off).
const DEFAULT_LOOP_DRY_RUN_LIMIT: usize = 2;
/// Most recent findings / directions injected into an iteration prompt. The
/// full lists persist and the dedup ledger spans the whole run; only the
/// prompt is windowed, so an endless run's per-iteration cost stays flat
/// instead of growing O(n) (cumulative O(n²) tokens).
const LOOP_PROMPT_FINDINGS: usize = 40;
const LOOP_PROMPT_DIRECTIONS: usize = 24;
const LOOP_PROMPT_HYPOTHESES: usize = 24;
const LOOP_EVIDENCE_REVIEW_INTERVAL: usize = 15;
/// Consecutive undeployed/HOLD iterations before suppressing stall reset,
/// breaking fake momentum, and firing the anti-hiding breaker.
pub(crate) const LOOP_HOLD_WARN_ITERS: usize = 2;
/// Consecutive micro-tolerance / narrow-topic tunnel iterations before
/// suppressing stall reset, breaking fake momentum, and forcing milestone graduation.
pub(crate) const LOOP_TUNNEL_WARN_ITERS: usize = 4;
/// Consecutive iterations whose admitted evidence cites only self-authored
/// markdown/checkpoint/runboard/state notes before suppressing stall reset.
pub(crate) const LOOP_LEDGER_ONLY_WARN_ITERS: usize = 2;
/// Default cap on consecutive undeployed/HOLD iterations before auto-pausing
/// (`0` = off; override with `ANGEL_LOOP_MAX_HOLD_STREAK`).
const DEFAULT_LOOP_MAX_HOLD_STREAK: usize = 5;
/// Default cap on consecutive micro-tweak/tunnel iterations before auto-pausing
/// (`0` = off; override with `ANGEL_LOOP_MAX_TUNNEL_STREAK`).
const DEFAULT_LOOP_MAX_TUNNEL_STREAK: usize = 8;
/// Default cap on consecutive stall-pivot cycles without genuine target progress
/// in non-podrace loops before auto-pausing (`0` = off; override with
/// `ANGEL_LOOP_MAX_STALL_PIVOTS`).
const DEFAULT_LOOP_MAX_STALL_PIVOTS: usize = 2;
const ACCEPTANCE_RED_MEMO_MAX_ATTEMPTS: u16 = 1_024;
const ACCEPTANCE_RED_MEMO_SUMMARY_CHARS: usize = 640;
const ACCEPTANCE_RED_MEMO_DETAIL_CHARS: usize = 3_200;

/// Lifecycle of the loop. Only `Running` arms new iterations; `Verifying` and
/// `AwaitingApproval` keep the loop "active" (polled) but don't arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopStatus {
    #[default]
    Idle,
    /// Capturing the pre-edit baseline test count (reward-hack guard) before the
    /// first iteration runs.
    Baselining,
    Running,
    /// Running the goal's acceptance command off-thread.
    Verifying,
    /// Waiting on the human to approve a SOTA escalation.
    AwaitingApproval,
    Paused,
    Done,
    Stopped,
    Failed,
}

/// The operator-selected route; stalls do not change the tier:
/// `Local` → `Swarm` (auto) → `Sota` (by approval). The full weight of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EscalationTier {
    /// Local fleet club (in-hand when it is already local; otherwise the
    /// smartest reachable non-SOTA seat). Can still delegate / swarm-test
    /// within the turn.
    #[default]
    Local,
    /// Local Mixture-of-Agents fan-out ([`SwarmClub`]) — more breadth, no approval.
    Swarm,
    /// A SOTA model, brought in only after explicit approval.
    Sota,
}

/// One iteration's summary (mirrors deli's `IterLog`, plus a timestamp).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoopIterLog {
    pub iteration: usize,
    pub direction: String,
    /// Evidence-backed findings admitted as progress this iteration.
    pub new_findings: usize,
    #[serde(default)]
    pub reported_findings: usize,
    #[serde(default)]
    pub unverified_findings: usize,
    #[serde(default)]
    pub tool_calls: usize,
    #[serde(default)]
    pub tool_errors: usize,
    #[serde(default)]
    pub duplicate_costly_actions: usize,
    /// Successful candidate/validation/submission/score actions observed this
    /// iteration. Novel receipts contribute to stall reset in every loop mode;
    /// podrace still excludes prose-only novelty from competition progress.
    #[serde(default)]
    pub outcome_progress: usize,
    /// Successful outcome fingerprints not observed on an earlier iteration.
    /// Repeated status polling must not keep an otherwise stalled loop alive.
    #[serde(default)]
    pub novel_outcome_actions: usize,
    /// Verified measurement/submission receipts observed this iteration.
    /// In podrace these are the only receipts that count as progress.
    #[serde(default)]
    pub verified_outcome_actions: usize,
    /// The Git-backed workspace fingerprint changed during this iteration.
    #[serde(default)]
    pub workspace_changed: bool,
    /// Actual candidate/editable source code inside the Git/competition repo
    /// changed during this iteration (excludes markdown notes, `memory/`,
    /// `HANDOFF.md`, and out-of-repo scratch churn).
    #[serde(default)]
    pub candidate_code_changed: bool,
    #[serde(default)]
    pub evidence_review: bool,
    pub stale_count: usize,
    pub ts_ms: u64,
}

/// A trustworthy failed acceptance receipt that may be replayed while both the
/// exact predicate and the Git-backed workspace evidence remain unchanged.
/// Optional/defaulted so pre-memo loop state loads without a schema migration.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptanceRedMemo {
    pub command: String,
    pub config_identity: String,
    pub workspace_fingerprint: String,
    pub summary: String,
    pub detail: String,
    /// Real executions and unchanged-red replays for this exact key. Bounded so
    /// a corrupt/endless persisted loop cannot overflow accounting.
    pub attempts: u16,
}

/// Runtime identity captured immediately before a real acceptance process is
/// launched. The post-run fingerprint must still match before a failure may be
/// memoized, preventing a mutating gate or concurrent edit from poisoning the
/// cache.
#[derive(Clone, Debug)]
pub struct PendingAcceptanceRun {
    pub command: String,
    pub config_identity: String,
    pub workspace_fingerprint: Option<String>,
}

/// Binary identity bound onto loop state (run-identity fields).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct LoopBinaryIdentity {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub source_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_info: Option<String>,
}

/// Paid vs cached token split accumulated from the turn ledger / estimates.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct LoopTokenSplit {
    #[serde(default)]
    pub paid_input: u64,
    #[serde(default)]
    pub cached_input: u64,
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LoopVerifierId {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub sha256: String,
}

/// One locally measured candidate, sourced from verified "measured:" receipts.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MeasuredCandidateRow {
    #[serde(default)]
    pub iteration: usize,
    #[serde(default)]
    pub utc: String,
    #[serde(default)]
    pub candidate_sha: String,
    #[serde(default)]
    pub base_sha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    #[serde(default)]
    pub verifier: LoopVerifierId,
    #[serde(default)]
    pub binary: LoopBinaryIdentity,
    /// The measurement's own output, as a short redacted excerpt of its last
    /// lines. The next iterations read their benchmark history from this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
}

/// When one entry of `LoopState::findings` was admitted (index-aligned; rows
/// from before stamping existed are zero and render without a time).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct FindingStamp {
    #[serde(default)]
    pub at_ms: u64,
    #[serde(default)]
    pub iteration: usize,
}

/// A project brief being gathered off the UI thread (see `brief.rs`).
pub(crate) struct BriefJob {
    loop_id: String,
    rx: Receiver<String>,
    started: Instant,
}

/// One `<board> submit` journaled by submit_identity after the tool ran.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SubmissionLogRow {
    #[serde(default)]
    pub iteration: usize,
    #[serde(default)]
    pub utc: String,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub commit_or_patch_sha: String,
    #[serde(default)]
    pub note_file_sha256: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub harness: String,
    #[serde(default)]
    pub exit_code: i32,
    #[serde(default)]
    pub platform_response_excerpt: String,
    #[serde(default)]
    pub outcome: String,
}

/// The persisted state of a loop run.
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct LoopState {
    pub id: String,
    /// Cockpit session that owns this run. Defaulted only for legacy snapshots;
    /// production starts always bind it before the first save so concurrent
    /// shells in one workspace cannot share autonomous-loop authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_session_id: Option<String>,
    /// Workspace this loop belongs to. Loop state is persisted per workspace so
    /// a paused run from one folder does not appear in a fresh folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// The task to pursue; empty => drive the active [`Goal`](crate::drive::goal::Goal).
    pub task: String,
    pub status: LoopStatus,
    pub tier: EscalationTier,
    pub iteration: usize,
    // --- budgets (0 = off) ---
    pub max_iters: usize,
    pub deadline_secs: u64,
    pub token_budget: usize,
    /// True only for snapshots written with unbounded defaults.
    #[serde(default)]
    pub operator_caps: bool,
    #[serde(default)]
    pub paused_for_cap: bool,
    pub tokens_spent: usize,
    pub started_ms: u64,
    /// Runtime-only start of the currently executing loop cycle. This is the timer
    /// shown in UI surfaces; `started_ms` remains the whole-run deadline anchor.
    #[serde(skip)]
    pub cycle_started_ms: Option<u64>,

    // --- cadence / stall ---
    pub interval_secs: u64,
    pub pivot: usize,
    pub stall_stop: usize,
    pub stale_count: usize,
    pub min_findings: usize,
    /// Consecutive iterations ending in undeployed/unpreviewed `HOLD` state.
    #[serde(default)]
    pub hold_streak: usize,
    /// Consecutive iterations locked in micro-tolerance / narrow-topic churn.
    #[serde(default)]
    pub tunnel_streak: usize,
    /// Consecutive iterations citing only self-authored ledger/handoff notes.
    #[serde(default)]
    pub ledger_only_streak: usize,
    /// Auto-pause ceiling for consecutive `HOLD` iterations (`0` = off).
    #[serde(default)]
    pub max_hold_streak: usize,
    /// Auto-pause ceiling for consecutive micro-tweak/tunnel iterations (`0` = off).
    #[serde(default)]
    pub max_tunnel_streak: usize,
    /// Consecutive stall-pivot cycles completed without genuine progress (persists
    /// across `loop_pivot_after_stall`'s `stale_count` reset so non-podrace loops
    /// cannot endlessly forget prior stalls).
    #[serde(default)]
    pub stall_pivots: usize,
    /// Auto-pause ceiling on consecutive stall-pivot cycles for non-podrace loops (`0` = off).
    #[serde(default)]
    pub max_stall_pivots: usize,

    // --- escalation ---
    pub sota_declined: bool,
    /// Deli mode: drive each iteration through the deli deep-think-over-time
    /// method ([`DeliClub`]) instead of a single agentic turn.
    pub deli: bool,
    /// Five-day unattended competition profile. Stall recovery stays live, but
    /// SOTA escalation (Codex / ChatGPT OAuth / other metered seats) still
    /// requires an explicit operator approval — it is a mode switch, not a
    /// silent failover.
    #[serde(default)]
    pub podrace: bool,

    // --- measured-candidate contract (competition loops) ---
    /// Podrace: steer measurement after this many registered iterations without a
    /// verified measured candidate (`0` = off). Read at loop start from
    /// `ANGEL_LOOP_FIRST_CANDIDATE_ITERS`.
    #[serde(default)]
    pub first_candidate_iters: usize,
    /// Novel verified benchmark/measure/verify/validate receipts this run.
    /// Count kept for older readers; enumerable rows live on the log.
    #[serde(default)]
    pub measured_candidates: usize,
    /// Duplicate of the count for readers that expect `_n`.
    #[serde(default)]
    pub measured_candidates_n: usize,
    /// Per-candidate identities (sha, score, verifier, binary).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measured_candidates_log: Vec<MeasuredCandidateRow>,
    /// Podrace: after the first measured candidate, this many further
    /// iterations without a submission receipt make the submission overdue
    /// (the directive rides first in the prompt); twice this many reinforces
    /// the directive (`0` = off). Read at loop start from
    /// `ANGEL_LOOP_FIRST_SUBMISSION_ITERS`. This steers measured candidates
    /// toward submission while the configured campaign budget remains active.
    #[serde(default)]
    pub first_submission_iters: usize,
    /// Iteration that registered the first measured candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_measured_iteration: Option<usize>,
    /// Novel verified submission receipts this run.
    #[serde(default)]
    pub submissions: usize,
    /// Submission count the submission clock last re-armed at. The clock
    /// restarts after every submission, so a run that uploaded once still has
    /// to keep sending its new measured winners (embryo podrace, 2026-10-26:
    /// one upload, then 17 measured candidates over 18 laps and none sent).
    #[serde(default)]
    pub submissions_seen: usize,
    /// Measured-candidate count at the last submission; the clock runs only
    /// while there are newer measured candidates than this.
    #[serde(default)]
    pub measured_at_submission: usize,
    /// Podrace wall-clock submission SLA (seconds since loop start or last live
    /// submission; `0` = off). Arms even when `measured_candidates == 0` so
    /// remote-scored or cross-host tracks cannot spin for hours without shipping.
    #[serde(default)]
    pub submission_sla_secs: u64,
    /// Podrace ceiling on repeated `submit --dry-run` runs without a live
    /// submission (`0` = off).
    #[serde(default)]
    pub dry_run_limit: usize,
    /// Epoch ms of loop start or the most recent live submission receipt.
    #[serde(default)]
    pub last_submission_ms: u64,
    /// Completed `submit --dry-run` invocations since the last live submission.
    #[serde(default)]
    pub dry_runs_since_submission: usize,
    /// Every stamped `<board> submit --model grok-4.6 --harness angelX` (accepted, refused, or rejected).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub submissions_log: Vec<SubmissionLogRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) submission_results:
        Vec<crate::agent::harness::cartridges::records::TerminalEvidence>,
    /// angelX binary identity at loop start / last change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<LoopBinaryIdentity>,
    /// Paid/cached/output token split alongside `tokens_spent`.
    #[serde(default)]
    pub tokens: LoopTokenSplit,
    /// The verification path is broken: a benchmark/verify/validate/submit
    /// action failed (bounded error tail) or the checkpoint declared
    /// `blocked`, and no verified receipt has landed since. Execution evidence
    /// is injected once per digest, then escalated after repeated blockage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier_blocked: Option<String>,
    #[serde(default)]
    pub verifier_failure: Option<crate::ui::toolstrip::VerifierFailure>,
    #[serde(default)]
    pub blocked_repeat_count: usize,
    #[serde(default)]
    pub blocked_first_iteration: usize,
    #[serde(default)]
    pub blocked_prompt_digest: Option<String>,
    /// Durable loop-level ledger; the harness turn ledger lives on another thread.
    #[serde(default)]
    pub escalations: Vec<serde_json::Value>,
    /// The loop watchdog's steps: soft checks, reviews and their verdicts,
    /// escalations, and the harness moving again (most recent last).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watchdog: Vec<WatchdogRecord>,

    // --- verifiable done-detection (pinned at start; reward-hack resistant) ---
    /// The goal's acceptance command, snapshotted at loop start so it can't change
    /// mid-run (a pinned, immutable predicate).
    pub accept_cmd: Option<String>,
    /// Pre-edit baseline of passing tests; a later "green" with fewer passes is a
    /// regression (tests deleted/disabled to fake a pass) and is rejected.
    pub baseline_passed: Option<usize>,
    /// Interrupted captures retain the status to restore after the baseline.
    /// Legacy captures lack this intent and conservatively restore Paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_resume_to: Option<LoopStatus>,
    /// Most recent red acceptance receipt. Reused only when the exact command,
    /// verifier configuration, and cryptographic workspace fingerprint match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failed_acceptance: Option<AcceptanceRedMemo>,

    // --- self-modification (`/self`; see self_loop.rs + docs/SELF_MODEL.md) ---
    /// This run edits the cockpit's **own crate** in an isolated git worktree.
    /// Done-detection runs the Layer-2 gate (build + tests + regression guard)
    /// instead of a shell acceptance command, and a green gate asks the operator
    /// to approve integration rather than finishing silently.
    #[serde(default)]
    pub self_edit: bool,
    /// The worktree branch holding the candidate self-edit (kept for integration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_branch: Option<String>,
    /// The live crate root the candidate merges back into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_root: Option<PathBuf>,
    /// The workspace the tools were rooted at before `/self` re-rooted them into
    /// the worktree — restored on integrate/discard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_prev_workspace: Option<PathBuf>,

    // --- operator steering (typed mid-run; see steer.rs) ---
    /// User notes queued while the loop was live. Each rides every subsequent
    /// iteration prompt: iterations run on fresh curated context, so a
    /// one-shot injection into the in-flight turn would be forgotten a cycle
    /// later.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steer_notes: Vec<String>,
    /// How many of `steer_notes` a completed iteration has already answered.
    /// Those ride on as standing guidance; only the rest are asked as new, so
    /// each fresh-context iteration does not answer the same question again
    /// (a bitcoin loop answered one steer four times in 40 s, 2026-09-24).
    #[serde(default)]
    pub steer_answered: usize,

    // --- accumulated ---
    /// Evidence-backed facts only. Model-proposed but unverified claims live in
    /// `hypotheses` and do not reset the stall counter.
    pub findings: Vec<String>,
    /// When each finding was admitted, index-aligned with `findings`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finding_stamps: Vec<FindingStamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hypotheses: Vec<String>,
    pub directions_tried: Vec<String>,
    /// The DIRECTION the last harvested iteration named (repeats included):
    /// the idea its acceptance verdict is an observation of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iteration_direction: Option<String>,
    pub log: Vec<LoopIterLog>,
    /// Immutable frontier snapshots captured only as a new iteration finishes.
    /// The committed checkpoint projects these into settlement receipts;
    /// reading a newer map cannot relabel historical excavation work.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) settlement_plans:
        BTreeMap<usize, crate::drive::together_settlement::planning::Input>,
    #[serde(default)]
    pub tool_calls_total: usize,
    #[serde(default)]
    pub tool_errors_total: usize,
    /// Persistent behavioral reward & momentum telemetry across turns/iterations.
    #[serde(default)]
    pub momentum: crate::agent::harness::MomentumSnapshot,
    /// Canonical costly-action keys retained across iterations. This catches an
    /// identical benchmark/submit disguised by a new output filename.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub costly_actions_seen: Vec<String>,
    /// Successful mutation/verification/submission/status fingerprints already
    /// credited as loop progress. Persisted so a restart cannot replay the same
    /// receipt to erase a stall.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcome_actions_seen: Vec<String>,
    /// Last observed Git-backed workspace state. This is the primary progress
    /// authority for ordinary builder loops: real edits count even when the
    /// model fails to narrate them as a newly cited prose finding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_workspace_fingerprint: Option<u64>,
    /// Last observed candidate/editable source fingerprint inside the Git or
    /// competition repository (ignores notes, `HANDOFF.md`, and scratch files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_candidate_fingerprint: Option<u64>,
    /// Normalized digest of the previous iteration's reply body. An
    /// effectively-identical consecutive reply is a restated plan, not
    /// progress, and must not reset staleness (overwatch 2026-09-25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reply_digest: Option<String>,
    pub last_error: Option<String>,
    /// A failed turn awaits paced retry. Unlike historical `last_error`, this
    /// clears after a completed reply or explicit resume and survives restart.
    #[serde(default)]
    pub retry_after_error: bool,
    /// An execution prerequisite failed. Persists across restarts and cannot
    /// be cleared by research novelty, workspace changes, or automatic tiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_blocker: Option<String>,
    /// The most recent setback the NEXT iteration must be told about — a failed
    /// acceptance check (with its actionable failure lines) or an iteration
    /// error. Iterations run on fresh curated context, so without this the next
    /// iteration re-walks the same path with no idea the last attempt failed or
    /// why. Injected into the next prompt, cleared when that reply is harvested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_setback: Option<String>,
    /// Information for the next iteration, never an order: the first-candidate
    /// clock's note that no measured candidate exists yet. Injected under its
    /// own header and cleared when that reply is harvested, like a setback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_note: Option<String>,
    /// Literal background child outcomes waiting for the next authorized cycle.
    /// These are process receipts, never credited as findings or acceptance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_proc_completions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) pending_recovery_contexts: Vec<crate::agent::club::RecoveryContextRef>,
    /// Durable recovery attempts, including interrupted artifact locations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub experiments: Vec<recovery::ExperimentRecord>,
    /// `HEAD` of the workspace when the run started: the anchor for the
    /// files-changed diff each iteration rides (commits mid-run stay visible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_rev: Option<String>,
    /// The project brief the harness gathered for this run (machine,
    /// benchmark, workspace map, notes, commits; see `brief.rs`), and when.
    /// It rides every iteration's system message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    #[serde(default)]
    pub brief_ms: u64,
    pub updated_ms: u64,

    // --- runtime-only (never serialized) ---
    #[serde(skip)]
    pub seen: HashSet<String>,
    #[serde(skip)]
    pub seen_hypotheses: HashSet<String>,
    /// Rows of `findings` / `log` already mirrored to the watchdog state dir
    /// this process-lifetime — the mirror appends the tail instead of
    /// rewriting O(n) content on every transition (O(n²) disk over an endless
    /// run). 0 (fresh start or resume) rewrites the file from scratch.
    #[serde(skip)]
    pub persisted_findings: std::cell::Cell<usize>,
    #[serde(skip)]
    pub persisted_log: std::cell::Cell<usize>,
    /// Runtime-only confirmation; deserialization alone is not save authority.
    #[serde(skip)]
    pub(crate) settlement_checkpoint: std::cell::RefCell<Option<DurableLoopEvents>>,
    #[serde(skip)]
    pub wake_at: Option<Instant>,
    /// The last iteration did nothing (at most `LOOP_IDLE_CALLS` tool calls
    /// and no finding, measurement, submission or edit): the next one waits
    /// `LOOP_IDLE_WAIT_SECS` unless a steer or a background result wakes it.
    /// Deli (reasoning-only) loops never idle-wait.
    #[serde(skip)]
    pub idle_wait: bool,
    #[serde(skip)]
    pub awaiting_turn: bool,
    /// Request tokens estimated when this iteration's turn was sent. The
    /// provider's own count replaces it when the turn reports usage.
    #[serde(skip)]
    pub iteration_input_estimate: u64,
    /// The provider reported this iteration's usage, so the harvest adds no
    /// reply estimate on top of it.
    #[serde(skip)]
    pub iteration_spend_reported: bool,
    /// `Some` only for the ordinary acceptance process currently in flight;
    /// self-edit gates use their separate fixed predicate and never populate it.
    #[serde(skip)]
    pub pending_acceptance: Option<PendingAcceptanceRun>,
}

impl LoopState {
    /// Replace this iteration's token estimates with the provider's own
    /// counts for the turn. Operator finding 2026-09-25: a pinning seat's 18
    /// iterations and ~930 tool rounds recorded ~72K tokens, because only the
    /// opening prompt and the final reply were ever estimated.
    pub(crate) fn settle_turn_spend(&mut self, input: u64, cache_read: u64, output: u64) {
        let estimate = std::mem::take(&mut self.iteration_input_estimate);
        self.tokens.paid_input = self.tokens.paid_input.saturating_sub(estimate);
        self.tokens.total = self.tokens.total.saturating_sub(estimate);
        self.tokens_spent = self.tokens_spent.saturating_sub(estimate as usize);
        // Most routes count cache reads inside the prompt total; a read larger
        // than the reported input means the route counted it separately.
        let (paid, prompt) = if cache_read > input {
            (input, input.saturating_add(cache_read))
        } else {
            (input - cache_read, input)
        };
        let spent = prompt.saturating_add(output);
        self.tokens.paid_input = self.tokens.paid_input.saturating_add(paid);
        self.tokens.cached_input = self.tokens.cached_input.saturating_add(cache_read);
        self.tokens.output = self.tokens.output.saturating_add(output);
        self.tokens.total = self.tokens.total.saturating_add(spent);
        self.tokens_spent = self.tokens_spent.saturating_add(spent as usize);
        self.iteration_spend_reported = true;
    }

    fn observe_verifier_failure(&mut self, tools: &ToolStripSnapshot) {
        if !self.podrace {
            return;
        }
        if !tools.verified_outcome_actions.is_empty() {
            self.verifier_blocked = None;
            self.verifier_failure = None;
            self.blocked_repeat_count = 0;
            self.blocked_prompt_digest = None;
            return;
        }
        if let Some(failure) = tools.verifier_failure_details.last()
            && self.verifier_failure.as_ref().map(|f| &f.failure_digest)
                != Some(&failure.failure_digest)
        {
            self.blocked_repeat_count = 0;
            self.blocked_prompt_digest = None;
            // Keep the first diagnostic for the digest: whitespace-only
            // tail changes must still update the same transcript row.
            self.verifier_failure = Some(failure.clone());
        }
        if let Some(failure) = &self.verifier_failure {
            if self.blocked_repeat_count == 0 {
                self.blocked_first_iteration = self.iteration;
            }
            self.blocked_repeat_count = self.blocked_repeat_count.saturating_add(1);
            self.verifier_blocked = Some(failure.diagnostic());
        }
    }

    pub(crate) fn clear_caps(&mut self) {
        self.max_iters = 0;
        self.deadline_secs = 0;
        self.token_budget = 0;
        self.operator_caps = true;
        crate::drive::deli::set_active_loop_runway(None);
    }

    pub(crate) fn cap_summary(&self) -> String {
        let mut caps = Vec::new();
        if self.max_iters > 0 {
            caps.push(format!("iterations {}", self.max_iters));
        }
        if self.deadline_secs > 0 {
            caps.push(format!("deadline {}s", self.deadline_secs));
        }
        if self.token_budget > 0 {
            caps.push(format!("tokens ~{}", self.token_budget));
        }
        if caps.is_empty() {
            "no cap".into()
        } else {
            format!("operator caps: {}", caps.join(" · "))
        }
    }

    /// A fresh run with budgets read from the environment.
    pub fn configured_from_env() -> Self {
        Self {
            id: gen_id(),
            operator_caps: true,
            max_iters: env_usize("ANGEL_LOOP_MAX_ITERS", DEFAULT_LOOP_MAX_ITERS),
            deadline_secs: env_u64("ANGEL_LOOP_DEADLINE_SECS", DEFAULT_LOOP_DEADLINE_SECS),
            token_budget: env_usize("ANGEL_LOOP_TOKEN_BUDGET", DEFAULT_LOOP_TOKEN_BUDGET),
            pivot: env_usize("ANGEL_LOOP_PIVOT", DEFAULT_LOOP_PIVOT),
            stall_stop: env_usize("ANGEL_LOOP_STALL_STOP", DEFAULT_LOOP_STALL_STOP),
            first_candidate_iters: env_usize(
                "ANGEL_LOOP_FIRST_CANDIDATE_ITERS",
                DEFAULT_LOOP_FIRST_CANDIDATE_ITERS,
            ),
            first_submission_iters: env_usize(
                "ANGEL_LOOP_FIRST_SUBMISSION_ITERS",
                DEFAULT_LOOP_FIRST_SUBMISSION_ITERS,
            ),
            submission_sla_secs: env_u64(
                "ANGEL_LOOP_SUBMISSION_SLA_SECS",
                DEFAULT_LOOP_SUBMISSION_SLA_SECS,
            ),
            dry_run_limit: env_usize("ANGEL_LOOP_DRY_RUN_LIMIT", DEFAULT_LOOP_DRY_RUN_LIMIT),
            max_hold_streak: env_usize("ANGEL_LOOP_MAX_HOLD_STREAK", DEFAULT_LOOP_MAX_HOLD_STREAK),
            max_tunnel_streak: env_usize(
                "ANGEL_LOOP_MAX_TUNNEL_STREAK",
                DEFAULT_LOOP_MAX_TUNNEL_STREAK,
            ),
            max_stall_pivots: env_usize(
                "ANGEL_LOOP_MAX_STALL_PIVOTS",
                DEFAULT_LOOP_MAX_STALL_PIVOTS,
            ),
            ..Default::default()
        }
    }
}

/// Off-thread work the controller is waiting on (held on `App`, not serialized).
pub(crate) enum LoopPending {
    /// Baseline capture: passing-test count for the regression guard. The
    /// status is what the run resumes to once the count lands — `Running` at
    /// loop start, the prior status on a mid-run `/goal cmd` re-pin (a re-pin
    /// while Paused must not un-pause the run as a side effect).
    Baseline(Receiver<usize>, LoopStatus),
    /// The goal's acceptance command, running on a worker thread.
    Verify(Receiver<VerifyResult>),
    /// Retired command owners: discard results, retain the slot until settlement.
    RetiredBaseline(Receiver<usize>),
    RetiredVerify(Receiver<VerifyResult>),
    /// A SOTA-escalation approval, answered via the standard approval modal.
    Approval(Receiver<Decision>),
    /// An integration approval for a gate-green self-edit (see `self_loop.rs`):
    /// approve merges the worktree branch into the live tree, deny keeps it.
    SelfIntegrate(Receiver<Decision>),
}

/// Result of running the goal's acceptance command.
pub(crate) struct VerifyResult {
    pub passed: bool,
    pub summary: String,
    /// Bounded, actionable failure lines (failing test names, panics, compiler
    /// errors) for the next iteration's prompt — empty on a pass.
    pub detail: String,
    /// The evaluator evidence behind a verdict the command actually produced;
    /// `None` for a replayed receipt, a command that could not run, or a gate
    /// that is not the acceptance command.
    pub receipt: Option<VerifyReceipt>,
}

/// Digests of one acceptance run's evaluator evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifyReceipt {
    pub manifest_sha256: String,
    pub workspace_sha256: String,
}

impl VerifyReceipt {
    fn of(evidence: &EvaluatorEvidence) -> Self {
        Self {
            manifest_sha256: evidence.manifest_sha256().to_string(),
            workspace_sha256: evidence.workspace_sha256().to_string(),
        }
    }
}

enum AcceptanceGatePlan {
    Execute(PendingAcceptanceRun),
    Replay(VerifyResult),
}

fn acceptance_config_identity(baseline_passed: Option<usize>) -> String {
    format!(
        "{}|source={}|{}|threshold={:08x}|baseline={}",
        env!("CARGO_PKG_VERSION"),
        crate::agent::harness::run_identity::source_sha256(),
        crate::drive::reinforce::TEST_VERIFIER_CONTRACT,
        verify_threshold().to_bits(),
        baseline_passed
            .map(|value| value.to_string())
            .unwrap_or_else(|| "none".to_string()),
    )
}

fn acceptance_workspace_fingerprint(workspace: &Path) -> Option<String> {
    crate::agent::harness::workspace_evidence_sha256(workspace)
        .filter(|fingerprint| fingerprint.len() == 64)
        .filter(|fingerprint| fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn clip_acceptance_receipt(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut clipped = text.chars().take(keep).collect::<String>();
    clipped.push('…');
    clipped
}

fn acceptance_memo_matches(
    memo: &AcceptanceRedMemo,
    command: &str,
    config_identity: &str,
    workspace_fingerprint: Option<&str>,
) -> bool {
    workspace_fingerprint.is_some_and(|fingerprint| {
        memo.command == command
            && memo.config_identity == config_identity
            && memo.workspace_fingerprint == fingerprint
    })
}

/// Decide whether an ordinary acceptance check must execute. `None` from the
/// cryptographic Git fingerprint is deliberately never reusable: ambiguity is
/// safer and cheaper than treating an untracked external state as unchanged.
fn prepare_acceptance_gate(
    state: &mut LoopState,
    command: &str,
    workspace: &Path,
) -> AcceptanceGatePlan {
    let config_identity = acceptance_config_identity(state.baseline_passed);
    let workspace_fingerprint = acceptance_workspace_fingerprint(workspace);
    if let Some(memo) = state.last_failed_acceptance.as_mut()
        && acceptance_memo_matches(
            memo,
            command,
            &config_identity,
            workspace_fingerprint.as_deref(),
        )
    {
        memo.attempts = memo
            .attempts
            .saturating_add(1)
            .min(ACCEPTANCE_RED_MEMO_MAX_ATTEMPTS);
        let summary = clip_acceptance_receipt(
            &format!(
                "unchanged red replay attempt {} (process skipped) · {}",
                memo.attempts, memo.summary
            ),
            ACCEPTANCE_RED_MEMO_SUMMARY_CHARS,
        );
        return AcceptanceGatePlan::Replay(VerifyResult {
            passed: false,
            summary,
            detail: memo.detail.clone(),
            receipt: None,
        });
    }

    // A changed command/config/workspace or an ambiguous fingerprint invalidates
    // the old receipt before the real process starts. If the process dies, the
    // old causal result must not silently return.
    state.last_failed_acceptance = None;
    AcceptanceGatePlan::Execute(PendingAcceptanceRun {
        command: command.to_string(),
        config_identity,
        workspace_fingerprint,
    })
}

/// Admit a failed result only when the command/config still match and the
/// workspace has the same trustworthy fingerprint before and after execution.
fn record_acceptance_result(
    state: &mut LoopState,
    run: PendingAcceptanceRun,
    result: &VerifyResult,
    workspace: &Path,
) {
    state.last_failed_acceptance = None;
    if result.passed
        || state.accept_cmd.as_deref() != Some(run.command.as_str())
        || acceptance_config_identity(state.baseline_passed) != run.config_identity
    {
        return;
    }
    let Some(before) = run.workspace_fingerprint else {
        return;
    };
    let Some(after) = acceptance_workspace_fingerprint(workspace) else {
        return;
    };
    if before != after {
        return;
    }
    state.last_failed_acceptance = Some(AcceptanceRedMemo {
        command: run.command,
        config_identity: run.config_identity,
        workspace_fingerprint: after,
        summary: clip_acceptance_receipt(&result.summary, ACCEPTANCE_RED_MEMO_SUMMARY_CHARS),
        detail: clip_acceptance_receipt(&result.detail, ACCEPTANCE_RED_MEMO_DETAIL_CHARS),
        attempts: 1,
    });
}

// ---------------------------------------------------------------------------
// Controller (impl App — lives here so it sits beside the LoopState it drives)
// ---------------------------------------------------------------------------

impl crate::App {
    fn loop_account_rl(&mut self) {
        let used = self.tools.rl().take_loop_tokens_for(&self.loop_ctl.id);
        self.loop_ctl.tokens_spent = self.loop_ctl.tokens_spent.saturating_add(used);
        self.loop_ctl.tokens.total = self.loop_ctl.tokens.total.saturating_add(used as u64);
    }

    fn loop_bind_rl(&mut self) -> Arc<dyn Club> {
        self.loop_account_rl();
        let club = self.loop_club();
        let deadline = (self.loop_ctl.deadline_secs > 0).then(|| {
            let elapsed = now_ms().saturating_sub(self.loop_ctl.started_ms);
            let remaining = self
                .loop_ctl
                .deadline_secs
                .saturating_mul(1000)
                .saturating_sub(elapsed);
            Instant::now()
                .checked_add(Duration::from_millis(remaining))
                .unwrap_or_else(Instant::now)
        });
        self.tools
            .rl()
            .bind_loop(crate::drive::rl_ctl::LoopCampaignContext {
                loop_id: self.loop_ctl.id.clone(),
                task: self.loop_task_text(),
                verify: self.loop_ctl.accept_cmd.clone(),
                club: Arc::clone(&club),
                deadline,
                remaining_tokens: (self.loop_ctl.token_budget > 0).then(|| {
                    self.loop_ctl
                        .token_budget
                        .saturating_sub(self.loop_ctl.tokens_spent)
                }),
            });
        club
    }

    /// True while a loop should keep being polled (running, verifying, or waiting
    /// on approval). Drives the run-loop's tick cadence.
    pub(crate) fn loop_active(&self) -> bool {
        matches!(
            self.loop_ctl.status,
            LoopStatus::Baselining
                | LoopStatus::Running
                | LoopStatus::Verifying
                | LoopStatus::AwaitingApproval
        )
    }

    /// `/loop …` command surface. Subcommands are tokenized from the raw arg, so
    /// `input.rs` only needs the `Option<String>` shape (symmetric with `/goal`).
    pub(crate) fn loop_command(&mut self, arg: Option<String>) -> String {
        let raw = arg.unwrap_or_default();
        let raw = raw.trim();
        let (verb, rest) = match raw.split_once(char::is_whitespace) {
            Some((v, r)) => (v.to_ascii_lowercase(), r.trim().to_string()),
            None => (raw.to_ascii_lowercase(), String::new()),
        };
        match verb.as_str() {
            "" => self.loop_open_dialog(String::new(), 0, false),
            "status" => self.loop_status_text(),
            "stop" => {
                self.loop_cancel_inflight();
                match self.loop_finish_with_checkpoint(LoopStatus::Stopped, "stopped by user") {
                    Ok(Some(notice)) => format!("loop stopped\n  {notice}"),
                    Ok(None) => "loop stopped".to_string(),
                    Err(error) => format!("loop stopped in memory; checkpoint failed: {error}"),
                }
            }
            "pause" => {
                self.loop_cancel_inflight();
                self.loop_ctl.status = LoopStatus::Paused;
                self.loop_ctl.wake_at = None;
                self.loop_ctl.cycle_started_ms = None;
                let checkpoint = save_checkpoint(&self.loop_ctl);
                self.start_lifecycle_ceremony(
                    crate::ui::viz::lifecycle_viz::CeremonyKind::LoopPaused,
                    self.loop_task_text(),
                );
                match checkpoint {
                    Ok(Some(notice)) => {
                        format!("loop paused — /loop resume to continue\n  {notice}")
                    }
                    Ok(None) => "loop paused — /loop resume to continue".to_string(),
                    Err(error) => format!("loop paused in memory; checkpoint failed: {error}"),
                }
            }
            "resume" | "continue" => self.loop_resume(),
            "restart" | "again" => self.loop_restart_dialog(rest, false),
            "clear" | "reset" => {
                self.loop_cancel_inflight();
                let workspace = self
                    .loop_ctl
                    .workspace
                    .clone()
                    .unwrap_or_else(|| self.tools.current_workspace().to_path_buf());
                let owner_session_id = self
                    .loop_ctl
                    .owner_session_id
                    .clone()
                    .unwrap_or_else(|| self.session.id.clone());
                self.loop_ctl = LoopState::default();
                match clear_file_for(Some(&workspace), Some(&owner_session_id)) {
                    Ok(Some(notice)) => format!("loop cleared; {notice}"),
                    Ok(None) => "loop cleared".to_string(),
                    Err(error) => {
                        format!("loop cleared in memory; checkpoint not removed: {error}")
                    }
                }
            }
            "sota" => {
                if self.loop_pending.is_some() {
                    "busy — wait for existing verifier work to drain before /loop sota".to_string()
                } else if !self.loop_active() {
                    "no active loop — start one first".to_string()
                } else if self.loop_sota_available() {
                    self.loop_request_sota();
                    "requesting approval to escalate to a SOTA model…".to_string()
                } else {
                    "no SOTA club configured (need an openai/codex club in the bag)".to_string()
                }
            }
            "now" | "fire" => {
                let (iv, task) = split_interval(&rest);
                self.loop_start_immediate(task, iv, false, false)
            }
            "every" | "start" | "run" | "go" => {
                let (iv, task) = split_interval(&rest);
                let (verb_lead, sub_rest) = split_word(&task);
                if verb_lead == "now" || verb_lead == "fire" || verb_lead == "immediate" {
                    self.loop_start_immediate(sub_rest.to_string(), iv, false, false)
                } else {
                    self.loop_open_dialog(task, iv, false)
                }
            }
            // Deli deep-think-over-time as the iteration method.
            "deli" | "deepthink" => {
                let (iv, task) = split_interval(&rest);
                self.loop_open_dialog(task, iv, true)
            }
            "podrace" | "competition" | "compete" | "race" => {
                let (iv, task) = split_interval(&rest);
                let (verb_lead, sub_rest) = split_word(&task);
                if verb_lead == "now"
                    || verb_lead == "go"
                    || verb_lead == "fire"
                    || verb_lead == "immediate"
                {
                    self.loop_start_immediate(sub_rest.to_string(), iv, false, true)
                } else {
                    self.loop_open_dialog_profile(task, iv, false, true)
                }
            }
            "iters" | "max" => self.loop_set_knob(&rest, |st, n| st.max_iters = n, "max iters"),
            "endless" | "forever" | "infinite" => {
                if self.loop_ctl.status == LoopStatus::Idle {
                    self.loop_open_dialog(rest, 0, false)
                } else {
                    let resume = self.loop_ctl.status == LoopStatus::Paused
                        && (self.loop_ctl.paused_for_cap
                            || budget_tripped(&self.loop_ctl).is_some()
                            || self.loop_ctl.last_setback.as_deref().is_some_and(|s| {
                                s.starts_with("budget reached:")
                                    || s.starts_with("operator cap reached:")
                            }));
                    self.loop_ctl.clear_caps();
                    save(&self.loop_ctl);
                    if resume {
                        format!("all operator caps cleared · {}", self.loop_resume())
                    } else {
                        "all operator caps cleared · no cap".to_string()
                    }
                }
            }
            "pivot" => self.loop_set_knob(&rest, |st, n| st.pivot = n, "pivot"),
            "stall" => self.loop_set_knob(&rest, |st, n| st.stall_stop = n, "stall pivot"),
            "min" => self.loop_set_knob(&rest, |st, n| st.min_findings = n, "min findings"),
            _ => {
                // Bare `/loop <task>` (with optional leading interval) opens the
                // in-world launcher; Start creates the fresh run.
                let (iv, task) = split_interval(raw);
                self.loop_open_dialog(task, iv, false)
            }
        }
    }

    fn loop_open_dialog(&mut self, task: String, interval: u64, deli: bool) -> String {
        self.loop_open_dialog_profile(task, interval, deli, false)
    }

    fn loop_open_dialog_profile(
        &mut self,
        task: String,
        interval: u64,
        deli: bool,
        podrace: bool,
    ) -> String {
        if self.loop_active() {
            return "a loop is already driving — /loop status, /loop stop, or /loop restart"
                .to_string();
        }
        let mut task = task.trim().to_string();
        let mut interval = interval;
        let mut deli = deli;
        let has_goal = self
            .goal
            .as_ref()
            .map(|g| !g.text.trim().is_empty())
            .unwrap_or(false);
        let (saved, set_aside) =
            match carry_on_if_set_aside(self.saved_loop_for_current_workspace()) {
                Ok(saved) => saved,
                Err(error) => return format!("saved loop checkpoint unreadable: {error}"),
            };
        if task.is_empty()
            && !has_goal
            && let Some(saved) = saved
        {
            task = saved.task;
            interval = saved.interval_secs;
            deli |= saved.deli;
        }
        if task.trim().is_empty() && !has_goal {
            return with_checkpoint_notice(
                "nothing to loop on — /loop <task>, or set a /goal first".to_string(),
                set_aside,
            );
        }
        self.loop_dialog = Some(if podrace {
            LoopLaunchDialog::podrace(task, interval)
        } else {
            LoopLaunchDialog::new(task, interval, deli)
        });
        self.loop_dialog_hits.clear();
        self.world.note_workshop();
        self.scryglass
            .navigate(crate::ui::scryglass::StageRoute::Workshop);
        let _ = self
            .module_host
            .activate(&crate::platform::runtime::ModuleId::new("artifacts"));
        let opened = if podrace {
            "competition podrace armed — 5 days, unlimited iterations/tokens; review then drop the flag"
                .to_string()
        } else {
            "loop card open — set laps, clock and fuel, then drop the flag".to_string()
        };
        with_checkpoint_notice(opened, set_aside)
    }

    fn loop_restart_dialog(&mut self, rest: String, deli: bool) -> String {
        let was_active = self.loop_active();
        self.loop_cancel_inflight();
        self.loop_ctl.last_failed_acceptance = None;
        let (saved, set_aside) =
            match carry_on_if_set_aside(self.saved_loop_for_current_workspace()) {
                Ok(saved) => saved,
                Err(error) => return format!("saved loop checkpoint unreadable: {error}"),
            };
        let limits = if self.loop_ctl.status != LoopStatus::Idle {
            Some(&self.loop_ctl)
        } else {
            saved.as_ref()
        }
        .filter(|state| state.operator_caps)
        .map(|state| crate::drive::loop_dialog::LoopLaunchSettings {
            deadline_secs: state.deadline_secs,
            max_iters: state.max_iters,
            token_budget: state.token_budget,
            podrace: state.podrace,
        });
        let task = if rest.trim().is_empty() {
            if !self.loop_ctl.task.trim().is_empty() {
                self.loop_ctl.task.clone()
            } else {
                saved.as_ref().map(|st| st.task.clone()).unwrap_or_default()
            }
        } else {
            rest.trim().to_string()
        };
        let interval = if self.loop_ctl.interval_secs > 0 {
            self.loop_ctl.interval_secs
        } else {
            saved.as_ref().map(|st| st.interval_secs).unwrap_or(0)
        };
        let deli = deli || self.loop_ctl.deli || saved.as_ref().is_some_and(|st| st.deli);
        let podrace = self.loop_ctl.podrace || saved.as_ref().is_some_and(|st| st.podrace);
        if was_active {
            self.loop_ctl.status = LoopStatus::Stopped;
            self.loop_ctl.wake_at = None;
            self.loop_ctl.cycle_started_ms = None;
        }
        if self.loop_ctl.status != LoopStatus::Idle {
            save(&self.loop_ctl);
        }
        let notice = self.loop_open_dialog_profile(task, interval, deli, podrace);
        let opened = if let (Some(dialog), Some(limits)) = (&mut self.loop_dialog, limits) {
            dialog.restore_settings(limits);
            "loop restart card open — saved operator limits retained exactly; review then drop the flag".into()
        } else {
            notice
        };
        with_checkpoint_notice(opened, set_aside)
    }

    fn loop_resume(&mut self) -> String {
        let loaded_saved = self.loop_ctl.status == LoopStatus::Idle;
        if loaded_saved {
            match self.saved_loop_for_current_workspace() {
                Ok(Some(saved)) => self.loop_ctl = saved,
                Ok(None) => return "no paused loop to resume".to_string(),
                Err(error) if set_aside_destination(&error).is_some() => {
                    return format!("{error}; no paused loop to resume");
                }
                Err(error) => return format!("loop resume refused: {error}"),
            }
        }
        let legacy_terminal_stall =
            self.loop_ctl.status == LoopStatus::Stopped && stall_limit_reached(&self.loop_ctl);
        if !(matches!(
            self.loop_ctl.status,
            LoopStatus::Paused | LoopStatus::Stopped | LoopStatus::Failed
        ) || loaded_saved
            && matches!(
                self.loop_ctl.status,
                LoopStatus::Running | LoopStatus::Baselining
            ))
        {
            let status = format!("{:?}", self.loop_ctl.status).to_ascii_lowercase();
            return format!("saved loop is {status} — /loop restart resets counters");
        }
        if let Some(why) = budget_tripped(&self.loop_ctl) {
            return format!(
                "saved loop is at budget: operator cap {why}; /loop endless clears all caps and resumes, or raise the cap then /loop resume"
            );
        }
        if legacy_terminal_stall {
            // Older builds terminally stopped after exhausting the escalation
            // ladder. An explicit `/loop resume` is sufficient authority to
            // recover that persisted work without throwing its ledger away.
            self.loop_ctl.stale_count = 0;
        }
        if self.loop_task_text().trim().is_empty() {
            return "no task or goal to resume — /loop start <task>".to_string();
        }
        // Explicit resume may retry immediately; automatic blocker recovery
        // uses the existing wake timer and retains its diagnostic.
        self.loop_ctl.blocked_repeat_count = 0;
        self.loop_ctl.blocked_prompt_digest = None;
        self.loop_ctl.execution_blocker = None;
        self.loop_ctl.retry_after_error = false;
        self.loop_ctl.hold_streak = 0;
        self.loop_ctl.tunnel_streak = 0;
        self.loop_ctl.ledger_only_streak = 0;
        self.loop_ctl.stall_pivots = 0;
        self.loop_ctl.last_error = None;
        self.loop_ctl.paused_for_cap = false;
        if self.loop_ctl.baseline_resume_to.is_some()
            || self.loop_ctl.status == LoopStatus::Baselining
        {
            self.loop_ctl.baseline_resume_to = Some(LoopStatus::Running);
            self.loop_ctl.status = LoopStatus::Baselining;
        } else {
            self.loop_ctl.status = LoopStatus::Running;
        }
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.cycle_started_ms = None;
        self.loop_ctl.wake_at = Some(Instant::now());
        self.loop_bind_rl();
        save(&self.loop_ctl);
        self.start_lifecycle_ceremony(
            crate::ui::viz::lifecycle_viz::CeremonyKind::LoopStart,
            self.loop_task_text(),
        );
        if legacy_terminal_stall {
            "loop resumed from legacy terminal stall — accumulated evidence preserved".to_string()
        } else {
            "loop resumed".to_string()
        }
    }

    fn saved_loop_for_current_workspace(&self) -> Result<Option<LoopState>, String> {
        load_for_session(self.tools.current_workspace(), &self.session.id)
    }

    pub(crate) fn loop_dialog_key(&mut self, code: KeyCode) -> bool {
        let mut start = false;
        let mut cancel = false;
        let note: Option<String> = None;
        if let Some(dialog) = self.loop_dialog.as_mut() {
            // While a custom length is being typed the entry owns every key:
            // digits edit it, Enter commits it, Esc drops it, and nothing slips
            // through to the workshop as an accidental start mid-number.
            if dialog.custom_entry_active() {
                match code {
                    KeyCode::Char(ch) if ch.is_ascii_digit() => {
                        dialog.custom_length_digit(ch);
                    }
                    KeyCode::Backspace | KeyCode::Delete => {
                        dialog.custom_length_backspace();
                    }
                    // An empty entry is refused and the chosen preset stands, so
                    // this key has nothing to report: it just commits what is typed.
                    KeyCode::Enter => {
                        let _ = dialog.commit_custom_length();
                    }
                    KeyCode::Esc => {
                        dialog.cancel_custom_length();
                    }
                    _ => {}
                }
                return true;
            }
            match code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => cancel = true,
                KeyCode::Tab | KeyCode::Down => dialog.focus_next(),
                KeyCode::BackTab | KeyCode::Up => dialog.focus_prev(),
                KeyCode::Left => dialog.adjust(false),
                KeyCode::Right => dialog.adjust(true),
                // Enter does what the help line promises ("Enter starts"):
                // it starts from any row. Only an explicit Cancel focus turns
                // it into a cancel — otherwise Enter on a settings row used to
                // silently adjust the row while the operator waited for a run
                // that never began (observed live, overwatch 2026-09-25).
                KeyCode::Enter => {
                    if dialog.focused_action() == Some(LoopDialogAction::Cancel) {
                        cancel = true;
                    } else {
                        start = true;
                    }
                }
                KeyCode::Char(' ') => match dialog.focused_action() {
                    Some(LoopDialogAction::Start) => start = true,
                    Some(LoopDialogAction::Cancel) => cancel = true,
                    _ => dialog.adjust(true),
                },
                KeyCode::Char('s') | KeyCode::Char('S') => start = true,
                _ => {}
            }
        }
        if start {
            let msg = self.loop_dialog_start();
            self.note(msg);
        } else if cancel {
            let msg = self.loop_dialog_cancel();
            self.note(msg);
        } else if let Some(msg) = note {
            self.note(msg);
        }
        true
    }

    pub(crate) fn loop_dialog_click(&mut self, x: u16, y: u16) -> bool {
        let action = self
            .loop_dialog_hits
            .iter()
            .find(|hit| point_in_rect(x, y, hit.rect))
            .map(|hit| hit.action);
        let Some(action) = action else {
            return false;
        };
        match action {
            LoopDialogAction::Start => {
                let msg = self.loop_dialog_start();
                self.note(msg);
            }
            LoopDialogAction::Cancel => {
                let msg = self.loop_dialog_cancel();
                self.note(msg);
            }
            _ => {
                if let Some(dialog) = self.loop_dialog.as_mut() {
                    dialog.apply(action);
                }
            }
        }
        true
    }

    fn loop_dialog_start(&mut self) -> String {
        let Some(dialog) = self.loop_dialog.take() else {
            return "loop workshop is not open".to_string();
        };
        let settings = dialog.settings();
        let is_handoff = dialog.is_handoff_rl();
        let shown = dialog.clone();
        self.loop_dialog_hits.clear();
        self.scryglass
            .controller
            .leave_route(crate::ui::scryglass::StageRoute::Workshop);
        let message = if is_handoff {
            self.handoff_rl_start_with_limits(dialog.task, dialog.interval_secs, Some(settings))
        } else {
            self.loop_start_with_limits(
                dialog.task,
                dialog.interval_secs,
                dialog.deli,
                Some(settings),
            )
        };
        // The flag is down: once the run is live, the card plays the start
        // and docks in the corner to follow it.
        let running = if is_handoff {
            self.handoff_rl.active
        } else {
            self.loop_active()
        };
        if running {
            self.loop_card.launched(shown, Instant::now());
        }
        // Starting the loop may activate its lifecycle ceremony, which focuses
        // Stage. Hand ownership back after that presentation is armed so compact
        // terminals keep the console visible while the operator steers.
        self.focus_module("core");
        message
    }

    fn loop_dialog_cancel(&mut self) -> String {
        let was_handoff = self.loop_dialog.as_ref().is_some_and(|d| d.is_handoff_rl());
        self.loop_dialog = None;
        self.loop_dialog_hits.clear();
        self.scryglass
            .controller
            .leave_route(crate::ui::scryglass::StageRoute::Workshop);
        self.focus_module("core");
        if was_handoff {
            "handoff-rl workshop closed".to_string()
        } else {
            "loop workshop closed".to_string()
        }
    }

    fn loop_set_knob(
        &mut self,
        rest: &str,
        set: impl FnOnce(&mut LoopState, usize),
        name: &str,
    ) -> String {
        match parse_usize_or_endless(rest) {
            Some(n) => {
                set(&mut self.loop_ctl, n);
                save(&self.loop_ctl);
                if n == 0 && name == "max iters" {
                    format!("{name} = ∞ · {}", self.loop_ctl.cap_summary())
                } else {
                    format!("{name} = {n}")
                }
            }
            None => format!(
                "usage: /loop {} N",
                name.split_whitespace().next().unwrap_or(name)
            ),
        }
    }

    /// Skip the workshop: arm the loop immediately with full limits.
    pub(crate) fn loop_start_immediate(
        &mut self,
        task: String,
        interval: u64,
        deli: bool,
        podrace: bool,
    ) -> String {
        if self.loop_active() {
            return "a loop is already driving — /loop status, /loop stop, or /loop restart"
                .to_string();
        }
        let limits = if podrace {
            Some(LoopLaunchDialog::podrace(task.clone(), interval).settings())
        } else {
            Some(LoopLaunchDialog::new(task.clone(), interval, deli).settings())
        };
        self.loop_start_with_limits(task, interval, deli, limits)
    }

    fn loop_start_with_limits(
        &mut self,
        task: String,
        interval: u64,
        deli: bool,
        limits: Option<LoopLaunchSettings>,
    ) -> String {
        let (task, max_iters_override) = parse_loop_start_options(&task);
        let has_goal = self
            .goal
            .as_ref()
            .map(|g| !g.text.trim().is_empty())
            .unwrap_or(false);
        if task.is_empty() && !has_goal {
            return "nothing to loop on — /loop <task>, or set a /goal first".to_string();
        }
        let mut st = LoopState::configured_from_env();
        st.owner_session_id = Some(self.session.id.clone());
        st.workspace = Some(self.tools.current_workspace().to_path_buf());
        st.start_rev = git_head(st.workspace.as_deref());
        st.last_workspace_fingerprint = st
            .workspace
            .as_deref()
            .and_then(crate::agent::harness::workspace_activity_fingerprint);
        let effective_task = if task.trim().is_empty() {
            self.goal.as_ref().map(|g| g.text.as_str()).unwrap_or("")
        } else {
            task.as_str()
        };
        st.last_candidate_fingerprint = st.workspace.as_deref().and_then(|ws| {
            crate::agent::harness::candidate_source_fingerprint_for_task(ws, effective_task)
        });
        st.task = task.clone();
        st.interval_secs = interval;
        st.deli = deli;
        if let Some(limits) = limits {
            st.deadline_secs = limits.deadline_secs;
            st.max_iters = limits.max_iters;
            st.token_budget = limits.token_budget;
            st.podrace = limits.podrace;
        }
        if let Some(max_iters) = max_iters_override {
            st.max_iters = max_iters;
        }
        // Replace intent without releasing any older command owner.
        self.loop_retire_pending();
        // Pin the acceptance command at start so the verifiable predicate can't be
        // swapped mid-run (a pinned, immutable predicate).
        st.accept_cmd = self
            .goal
            .as_ref()
            .and_then(|g| g.accept_cmd.clone())
            .filter(|c| !c.trim().is_empty());
        let started = now_ms();
        st.started_ms = started;
        st.updated_ms = started;
        st.last_submission_ms = started;
        st.binary = Some(evidence::loop_binary_identity());
        st.tokens = LoopTokenSplit::default();
        st.wake_at = Some(Instant::now());
        self.loop_ctl = st;
        // If a verifiable command is pinned, capture the PRE-EDIT baseline pass
        // count first (reward-hack guard); otherwise run immediately.
        if let Some(cmd) = self.loop_ctl.accept_cmd.clone() {
            self.loop_spawn_baseline(cmd, LoopStatus::Running);
        } else {
            self.loop_ctl.status = LoopStatus::Running;
        }
        self.loop_bind_rl();
        let checkpoint = save_checkpoint(&self.loop_ctl);
        persist_state_dir(&self.loop_ctl);
        let what = if task.is_empty() {
            format!(
                "goal: {}",
                self.goal.as_ref().map(|g| g.text.trim()).unwrap_or("")
            )
        } else {
            task
        };
        let method = if self.loop_ctl.podrace {
            " · competition podrace"
        } else if deli {
            " · deli deep-think"
        } else {
            ""
        };
        self.start_lifecycle_ceremony(
            crate::ui::viz::lifecycle_viz::CeremonyKind::LoopStart,
            what.clone(),
        );
        let mut started = format!(
            "loop started → {what}{method}\n  {} · stall pivot {} · pivot {} · interval {}s",
            self.loop_ctl.cap_summary(),
            self.loop_ctl.stall_stop,
            self.loop_ctl.pivot,
            self.loop_ctl.interval_secs
        );
        // A mistyped ANGEL_CARTRIDGE falls back to the default cartridge;
        // say so where the operator is looking.
        if let Some(error) = crate::agent::harness::cartridges::selection_error() {
            started.push_str(&format!("\n  {error}"));
        }
        match checkpoint {
            Ok(Some(notice)) => started.push_str(&format!("\n  {notice}")),
            Err(error) => started.push_str(&format!("\n  checkpoint failed: {error}")),
            Ok(None) => {}
        }
        started
    }

    /// Arm the next iteration if the loop is running, idle of in-flight work, and
    /// its interval has elapsed. Called from `advance()` when nothing is pending.
    pub(crate) fn loop_arm(&mut self) {
        if !self.loop_active() {
            self.tools.rl().end_loop();
        }
        self.loop_account_rl();
        if self.exit_request.is_some()
            || self.thinking.is_some()
            || self.bg_job.is_some()
            || self.loop_pending.is_some()
        {
            return; // single-flight: never collide with in-flight work
        }
        if self.loop_ctl.status == LoopStatus::Baselining && !self.loop_ctl.awaiting_turn {
            if self
                .loop_ctl
                .wake_at
                .is_some_and(|wake| Instant::now() < wake)
            {
                return;
            }
            if let Some(why) = budget_tripped(&self.loop_ctl) {
                self.loop_pause_for_budget(&why);
                return;
            }
            let resume_to = self
                .loop_ctl
                .baseline_resume_to
                .unwrap_or(LoopStatus::Paused);
            if let Some(cmd) = self
                .loop_ctl
                .accept_cmd
                .clone()
                .filter(|cmd| !cmd.trim().is_empty())
            {
                self.loop_spawn_baseline(cmd, resume_to);
            } else {
                self.loop_finish(
                    LoopStatus::Paused,
                    "baseline capture has no pinned command; rebind /goal cmd before resuming",
                );
            }
            return;
        }
        if self.loop_ctl.status != LoopStatus::Running || self.loop_ctl.awaiting_turn {
            return;
        }
        if let Some(w) = self.loop_ctl.wake_at
            && Instant::now() < w
        {
            return; // interval pacing — no blocking sleep, just a timer check
        }
        if !self.loop_brief_ready() {
            return; // the first iteration waits (bounded) for its brief
        }
        if let Some(why) = budget_tripped(&self.loop_ctl) {
            self.loop_pause_for_budget(&why);
            return;
        }
        // A goal-driving loop consumes the standing goal's round budget: each
        // armed iteration is one continuation round, and a spent budget (or a
        // blocked/done/paused goal) pauses the run instead of letting the
        // loop outlive its objective.
        if self.loop_ctl.task.trim().is_empty() {
            match self.loop_goal_gate() {
                Ok(Some(why)) => {
                    self.loop_pause_for_goal_gate(&why);
                    return;
                }
                Err(error) => {
                    self.loop_ctl.last_error = Some(error.clone());
                    self.loop_ctl.last_setback = Some(error.clone());
                    self.note(format!(
                        "loop · {error}; retry in at least 60s before starting a model turn"
                    ));
                    self.loop_schedule_next();
                    if self.loop_ctl.status == LoopStatus::Running {
                        let retry_at = Instant::now() + Duration::from_secs(60);
                        self.loop_ctl.wake_at =
                            Some(self.loop_ctl.wake_at.unwrap_or(retry_at).max(retry_at));
                        save(&self.loop_ctl);
                    }
                    return;
                }
                Ok(None) => {}
            }
        }
        // The goal can be cleared mid-run; a loop driving an empty objective is
        // never what's wanted, so stop cleanly rather than prompt on nothing.
        if self.loop_task_text().trim().is_empty() {
            self.loop_finish(LoopStatus::Stopped, "no task and the goal was cleared");
            return;
        }
        // Fold any steers still queued (typed between iterations, or missed by
        // a turn that ended first) into the persistent notes so this
        // iteration's prompt — and every later one — carries them.
        for msg in self.steer_queue.drain() {
            let text = msg.content.trim().to_string();
            if !text.is_empty() && !self.loop_ctl.steer_notes.contains(&text) {
                if steer_flags_avoidance_or_micro_tweaks(&text) {
                    break_fake_momentum(&mut self.loop_ctl.momentum);
                    let pivot_floor = self.loop_ctl.pivot.max(2);
                    if self.loop_ctl.stale_count < pivot_floor {
                        self.loop_ctl.stale_count = pivot_floor;
                    }
                }
                self.loop_ctl.steer_notes.push(text);
            }
        }
        self.loop_start_experiment_if_due();
        let club = self.loop_bind_rl();
        let convo = self.loop_iteration_convo();
        self.loop_ctl.blocked_prompt_digest = self
            .loop_ctl
            .verifier_failure
            .as_ref()
            .map(|f| f.failure_digest.clone());
        self.loop_ctl.pending_proc_completions.clear();
        self.loop_ctl.pending_recovery_contexts.clear();
        // Count the request (input) tokens toward the budget now; the reply
        // (output) tokens are added on harvest. Together they bound spend.
        let convo_tokens: usize = convo.iter().map(|m| est_tokens(&m.content)).sum();
        self.loop_ctl.tokens_spent += convo_tokens;
        self.loop_ctl.tokens.paid_input = self
            .loop_ctl
            .tokens
            .paid_input
            .saturating_add(convo_tokens as u64);
        self.loop_ctl.tokens.total = self
            .loop_ctl
            .tokens
            .total
            .saturating_add(convo_tokens as u64);
        self.loop_ctl.iteration_input_estimate = convo_tokens as u64;
        self.loop_ctl.iteration_spend_reported = false;
        evidence::refresh_binary(&mut self.loop_ctl);
        let requested_route = club.route_identity();
        let label = club.label().to_string();
        let n = self.loop_ctl.iteration + 1;
        let tier = match self.loop_ctl.tier {
            EscalationTier::Local => "",
            EscalationTier::Swarm => " · swarm",
            EscalationTier::Sota => " · SOTA",
        };
        let mut status = format!("loop · iteration {n}{tier} ({label})");
        // HUD truth: measured/submitted receipts and a blocked verifier are
        // the run's real competition state, not the iteration count.
        status.push_str(&format!(
            " · measured {} · submitted {}",
            self.loop_ctl.measured_candidates, self.loop_ctl.submissions
        ));
        if self.loop_ctl.verifier_blocked.is_some() {
            status.push_str(" · VERIFIER BLOCKED");
        }
        status.push_str(" …");
        self.note(status);
        self.loop_ctl.awaiting_turn = true;
        self.loop_ctl.cycle_started_ms = Some(now_ms());
        self.loop_ctl.wake_at = None;
        self.reasoning.clear();
        self.reasoning_text_sanitizer.reset();
        self.reasoning_shown = 0;
        self.thinking = Some(Thinking::spawn(
            label,
            club,
            Arc::clone(&self.tools),
            Arc::from(convo),
            Arc::clone(&self.steer_queue),
            self.session.clone(),
            requested_route,
            Some(self.loop_ctl.id.clone()),
        ));
    }

    /// Record a mid-run steer against the live loop so it rides every later
    /// iteration prompt (fresh-context iterations forget one-shot injections).
    /// A no-op when no loop is active; exact-duplicate notes are folded.
    pub(crate) fn loop_note_steer(&mut self, text: &str) {
        if !self.loop_active() {
            return;
        }
        let text = text.trim();
        if text.is_empty() || self.loop_ctl.steer_notes.iter().any(|n| n == text) {
            return;
        }
        self.loop_ctl.steer_notes.push(text.to_string());
        if steer_flags_avoidance_or_micro_tweaks(text) {
            break_fake_momentum(&mut self.loop_ctl.momentum);
            let pivot_floor = self.loop_ctl.pivot.max(2);
            if self.loop_ctl.stale_count < pivot_floor {
                self.loop_ctl.stale_count = pivot_floor;
            }
        }
        // A waiting loop reads a new note now, not after its idle wait.
        if !self.loop_ctl.awaiting_turn {
            self.loop_ctl.wake_at = Some(Instant::now());
        }
        save(&self.loop_ctl);
    }

    /// `/goal cmd <check>` while a loop is live: re-pin the acceptance command on
    /// the run. The pin exists to stop the *model* swapping the predicate mid-run
    /// (reward hacking); the operator explicitly rebinding it from the composer is
    /// the intended override. The old command's baseline is dropped so its
    /// pass-count can't misjudge the new predicate — and, because the regression
    /// guard only applies while a baseline EXISTS, a fresh one is recaptured
    /// against the new command; dropping it alone silently disarmed the guard
    /// for the rest of the run. Returns `None` when no live run was re-pinned,
    /// else `Some(recapturing)`. A retired verifier/baseline queues fresh capture;
    /// a foreground turn still needs a quiet re-pin. Neither reports a capture
    /// as running before its command is actually admitted.
    pub(crate) fn repin_loop_accept_cmd(&mut self, cmd: &str) -> Option<bool> {
        if self.loop_ctl.self_edit {
            self.note(
                "self · acceptance is the fixed Layer-2 gate; /goal cmd does not re-pin it"
                    .to_string(),
            );
            return None;
        }
        if matches!(
            self.loop_ctl.status,
            LoopStatus::Idle | LoopStatus::Done | LoopStatus::Stopped | LoopStatus::Failed
        ) {
            return None;
        }
        self.loop_ctl.accept_cmd = Some(cmd.to_string());
        self.loop_ctl.baseline_passed = None;
        // An operator re-pin is an explicit predicate/configuration change,
        // even when the new text happens to equal the old command.
        self.loop_ctl.last_failed_acceptance = None;
        // Retire the old capture without releasing its command slot. Persist
        // new capture intent and admit it after the old command settles.
        let stale_resume = match self.loop_pending.as_ref() {
            Some(LoopPending::Baseline(_, resume_to)) => Some(*resume_to),
            Some(LoopPending::RetiredBaseline(_)) => Some(match self.loop_ctl.status {
                LoopStatus::Baselining => self
                    .loop_ctl
                    .baseline_resume_to
                    .unwrap_or(LoopStatus::Paused),
                status => status,
            }),
            Some(LoopPending::Verify(_) | LoopPending::RetiredVerify(_)) => {
                Some(match self.loop_ctl.status {
                    LoopStatus::Verifying => LoopStatus::Running,
                    LoopStatus::Baselining => self
                        .loop_ctl
                        .baseline_resume_to
                        .unwrap_or(LoopStatus::Paused),
                    status => status,
                })
            }
            _ => None,
        };
        if let Some(resume_to) = stale_resume {
            self.loop_retire_pending();
            self.loop_ctl.pending_acceptance = None;
            self.loop_spawn_baseline(cmd.to_string(), resume_to);
            return Some(false); // queued, not yet executing the new predicate
        }
        let quiescent =
            self.loop_pending.is_none() && !self.loop_ctl.awaiting_turn && self.thinking.is_none();
        let recapturing = if quiescent {
            let resume_to = stale_resume.unwrap_or(match self.loop_ctl.status {
                LoopStatus::Baselining => self
                    .loop_ctl
                    .baseline_resume_to
                    .unwrap_or(LoopStatus::Paused),
                s => s,
            });
            self.loop_spawn_baseline(cmd.to_string(), resume_to);
            matches!(self.loop_pending, Some(LoopPending::Baseline(..)))
        } else {
            false
        };
        save(&self.loop_ctl);
        Some(recapturing)
    }

    /// The effective task text the loop is pursuing — its own `task`, else the
    /// active goal's text.
    pub(crate) fn loop_task_text(&self) -> String {
        if self.loop_ctl.task.trim().is_empty() {
            self.goal
                .as_ref()
                .map(|g| g.text.clone())
                .unwrap_or_default()
        } else {
            self.loop_ctl.task.clone()
        }
    }

    /// The fresh, minimal conversation for one iteration: the orchestrator system
    /// prompt + the loop-worker instruction + the active goal, then a curated-state
    /// user prompt. Deliberately NOT `self.history` — fresh context per iteration
    /// is deli's anti-poisoning guard, and keeps loop turns out of the user thread.
    pub(crate) fn loop_iteration_convo(&self) -> Vec<ChatMsg> {
        // Loop workers do NOT inherit the cockpit system prompt (skills catalog,
        // magic keywords, harness capabilities). Their authority is the active
        // competition package's worker profile + the worker route `⠻⠁` + the goal: no
        // skill/secret surface hands off into an autonomous loop.
        let mut system = String::new();
        if self.loop_active()
            && let Some(cartridge) = crate::agent::harness::cartridges::active()
            && !cartridge.worker().is_empty()
        {
            system.push_str(cartridge.worker());
            system.push_str("\n\n");
        }
        // The worker's frame is `⠻⠁`; its words are the ledger pages.
        system.push_str(&crate::agent::harness::book::er_loop::WORKER.cells());
        let gb = self.goal_context_block(None);
        if !gb.is_empty() {
            system.push_str("\n\n");
            system.push_str(gb.trim_end());
        }
        if let Some(brief) = self.loop_ctl.brief.as_deref().filter(|b| !b.is_empty()) {
            system.push_str(&format!(
                "\n\n{} {}\n",
                crate::agent::harness::book::er_loop::BRIEF.cells(),
                brief::age(brief::now_secs(), self.loop_ctl.brief_ms / 1000)
            ));
            system.push_str(brief.trim_end());
        }

        // Deliberate worker deposition, not arbitrary file discovery or model
        // success prose. Publication waits for the canonical iteration save;
        // the host explicitly admits the manifest with /dungeon deposit.
        if let Ok(Some(site)) = self.world.settlement_site()
            && site.associated()
            && !self.loop_ctl.id.is_empty()
        {
            system.push_str(
                &crate::drive::together_settlement::exhibits::worker_contract(
                    &site.id,
                    &self.loop_ctl.id,
                    self.loop_ctl.iteration.saturating_add(1),
                ),
            );
        }

        let task = self.loop_task_text();
        // A structural pivot is asked for every `pivot` stale iterations — not on every
        // iteration after the first stall. In podrace mode `stale_count` is never reset, so the
        // old `>=` rode every prompt from iteration 2 on and the model re-framed its approach each
        // iteration instead of finishing an experiment (operator finding 2026-09-11, qwen38 loop).
        let pivot = self.loop_ctl.pivot > 0
            && self.loop_ctl.stale_count >= self.loop_ctl.pivot
            && self
                .loop_ctl
                .stale_count
                .is_multiple_of(self.loop_ctl.pivot);
        let builder_rhythm =
            (!self.loop_ctl.podrace && !self.loop_ctl.deli && !crate::drive::comp_mode::enabled())
                .then(
                    || crate::drive::labyrinth::search_wheel::BuilderRhythmState {
                        iteration: self.loop_ctl.iteration,
                        stale_count: self.loop_ctl.stale_count,
                        pivot: self.loop_ctl.pivot,
                        stall_pivots: self.loop_ctl.stall_pivots,
                        tunnel_streak: self.loop_ctl.tunnel_streak,
                        hold_streak: self.loop_ctl.hold_streak,
                        tunnel_warn: LOOP_TUNNEL_WARN_ITERS,
                        hold_warn: LOOP_HOLD_WARN_ITERS,
                    },
                );
        let clean_slate_deanchor = builder_rhythm.is_some_and(|r| r.clean_slate_breakout());
        // Window what rides the prompt: the dedup ledger (`seen`) spans the whole
        // run, so a finding older than the window still registers as stale if
        // restated — only the prompt cost is bounded, not the loop's memory.
        // During clean-slate breakout, trim the recent direction trail to 6 items
        // so a long tail of micro-tweak directions cannot re-anchor the worker.
        let dir_window = if clean_slate_deanchor {
            LOOP_PROMPT_DIRECTIONS.min(6)
        } else {
            LOOP_PROMPT_DIRECTIONS
        };
        let f_skip = self
            .loop_ctl
            .findings
            .len()
            .saturating_sub(LOOP_PROMPT_FINDINGS);
        let d_skip = self
            .loop_ctl
            .directions_tried
            .len()
            .saturating_sub(dir_window);
        let h_skip = self
            .loop_ctl
            .hypotheses
            .len()
            .saturating_sub(LOOP_PROMPT_HYPOTHESES);
        // Open leads are presented by `curated_prompt` itself, so the in-turn
        // deli driver and this cross-turn controller show them identically.
        let findings = self.loop_stamped_findings(f_skip);
        let mut prompt = curated_prompt(
            &task,
            &findings,
            &self.loop_ctl.hypotheses[h_skip..],
            &self.loop_ctl.directions_tried[d_skip..],
            pivot,
            EvidenceRegime::Grounded,
        );
        prompt.push_str(&crate::drive::labyrinth::context(
            self.tools.current_workspace(),
            &task,
        ));
        prompt.push_str(&format!(
            "\n\niteration {} · {}",
            self.loop_ctl.iteration,
            self.loop_ctl.cap_summary()
        ));
        // Blocker-first: while the verification path is broken, restoring it
        // outranks every other instruction — a fresh optimization direction
        // is exactly the runaway this must prevent. Rides FIRST.
        if let Some(diagnostic) = &self.loop_ctl.verifier_blocked
            && self.loop_ctl.verifier_failure.as_ref().is_none_or(|f| {
                self.loop_ctl.blocked_prompt_digest.as_ref() != Some(&f.failure_digest)
            })
        {
            prompt.push_str(&format!(
                "\n\n{}\n{diagnostic}",
                ou_checkpoints::BLOCKED.cells()
            ));
        }
        // Submission-overdue: measured candidates exist, wall-clock SLA expired,
        // or repeated `--dry-run` calls occurred with no live submission.
        // Rides right behind the blocker; research is not an acceptable outcome.
        if self.loop_submission_overdue() {
            let since = self.loop_iters_since_first_measurement().unwrap_or(0);
            let elapsed_min = self
                .loop_secs_since_last_submission()
                .map(|secs| secs / 60)
                .unwrap_or(0);
            let dry_runs = self.loop_ctl.dry_runs_since_submission;
            prompt.push_str(&format!(
                "\n\n{} measured={} submissions={} iterations_since_first_measurement={since} elapsed_min={elapsed_min} dry_runs_without_submit={dry_runs}",
                ou_checkpoints::OVERDUE.cells(),
                self.loop_ctl.measured_candidates,
                self.loop_ctl.submissions
            ));
            if self.loop_dry_run_stall() {
                prompt.push_str(&format!(
                    "\nRepeated submit --dry-run ({dry_runs}x) with 0 live submissions since the last submit: fire the live submit command on your best verified candidate NOW or abandon this cut for a higher-leverage structural change. Do not run another --dry-run without submitting."
                ));
            } else if self.loop_wall_submission_overdue()
                && self.loop_ctl.measured_candidates <= self.loop_ctl.measured_at_submission
            {
                prompt.push_str(&format!(
                    "\nWall-clock submission SLA reached ({elapsed_min}m without a live submission and 0 local board-verifier receipts): stop open-ended exploration — converge on the highest-probability path to a strict frontier win, and on remote-scored or constrained-memory tracks submit as soon as build, unit/static checks, and focused component parity prove a strict gain (do not submit ties or unverified drafts)."
                ));
            }
        }
        if f_skip > 0 || d_skip > 0 {
            prompt.push_str(&format!(
                "\n\n{} findings_elided={f_skip} directions_elided={d_skip}",
                ou_checkpoints::WINDOW.cells()
            ));
        }
        let next_iteration = self.loop_ctl.iteration + 1;
        if next_iteration.is_multiple_of(LOOP_EVIDENCE_REVIEW_INTERVAL) {
            prompt.push_str("\n\n");
            prompt.push_str(&ou_checkpoints::REVIEW.cells());
            prompt.push_str(
                "\n\n[SCOPE & MILESTONE GRADUATION AUDIT] Audit your progress against the ORIGINAL operator goal — NOT against STATE.md, CHECKPOINT.md, or your previous trial's micro-next-step.\n\
                 - List which major operator deliverables have actually SHIPPED into the real target vs. which major milestones remain UNSTARTED.\n\
                 - If the last 5+ iterations spent effort refining sub-millimeter tolerances, inventing self-generated prerequisites, proliferating versioned micro-probes, or stacking undeployed HOLD patches on a single detail: STOP. Graduate or park that detail now and jump to the next unstarted macro milestone, or state the exact blocker to the operator.",
            );
        }
        // The working tree is ground truth the prose findings can't carry:
        // without it an iteration re-makes or contradicts edits it can't see.
        if let Some(diff) = self.loop_workspace_diff() {
            prompt.push_str(&format!("\n\n{}\n", ow_ledgers::FILES.cells()));
            prompt.push_str(&diff);
        }
        if let Some(ledger) = self.loop_measurement_ledger() {
            prompt.push_str(&format!("\n\n{}\n", ow_ledgers::MEASUREMENTS.cells()));
            prompt.push_str(&ledger);
        }
        // Operator steering rides every iteration: fresh-context iterations
        // would otherwise forget a note the user sent mid-run a cycle later.
        // A note an earlier iteration already answered stays as guidance and
        // is not asked again; only unanswered notes are new messages.
        let answered = self
            .loop_ctl
            .steer_answered
            .min(self.loop_ctl.steer_notes.len());
        let (standing, fresh) = self.loop_ctl.steer_notes.split_at(answered);
        if !standing.is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(&ow_ledgers::STEER_STANDING.cells());
            for note in standing {
                prompt.push_str("\n- ");
                prompt.push_str(note);
            }
        }
        if !fresh.is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(&ow_ledgers::STEER_FRESH.cells());
            for note in fresh {
                prompt.push_str("\n- ");
                prompt.push_str(note);
            }
            if fresh
                .iter()
                .any(|note| steer_flags_avoidance_or_micro_tweaks(note))
            {
                prompt.push_str(
                    "\n\n[OPERATOR SCOPE CORRECTION — OVERRIDES STATE.md / HANDOFF NEXT-STEPS] \
                     The operator flagged micro-tweaking, hiding, or scope avoidance. Discard any self-authored micro-tolerance next-step in STATE.md/CHECKPOINT.md/RUNBOARD.md immediately, abandon narrow polishing on the current detail, and make a concrete macro leap on the operator's core request.",
                );
            }
        }
        // Hand the fresh-context iteration its predecessor's failure — without
        // this it re-declares done down the exact same path, verbatim.
        if !self.loop_ctl.pending_proc_completions.is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(&ow_ledgers::OUTCOMES.cells());
            for outcome in &self.loop_ctl.pending_proc_completions {
                prompt.push_str("\n- ");
                prompt.push_str(outcome);
            }
        }
        if let Some(setback) = &self.loop_ctl.last_setback {
            prompt.push_str(&format!("\n\n{}\n", ou_checkpoints::SETBACK.cells()));
            prompt.push_str(setback);
        }
        if let Some(note) = &self.loop_ctl.loop_note {
            prompt.push_str(&format!("\n\n{}\n", ou_checkpoints::NOTE.cells()));
            prompt.push_str(note);
        }
        self.loop_experiment_context(&mut prompt);
        match self.loop_ctl.tier {
            EscalationTier::Swarm => {
                prompt.push_str(&format!("\n\n{}", er_loop::TIER_SWARM.cells()));
            }
            EscalationTier::Sota => {
                prompt.push_str(&format!("\n\n{}", er_loop::TIER_SOTA.cells()));
            }
            EscalationTier::Local => {}
        }
        // How this iteration may end, and podrace, are routes; their words
        // (the exact `LOOP_DONE` line included) are the ledger pages.
        let ending = if self.loop_ctl.self_edit {
            ou_checkpoints::DONE_SELF
        } else if self.loop_ctl.accept_cmd.is_some() {
            ou_checkpoints::DONE_ACCEPT
        } else {
            ou_checkpoints::DONE_OPEN
        };
        prompt.push_str(&format!("\n\n{}", ending.cells()));
        if self.loop_ctl.podrace {
            prompt.push_str(&format!("\n\n{}", er_loop::PODRACE.cells()));
        }
        if let Some(wheel) = self.loop_search_wheel_directive(self.tools.current_workspace(), &task)
        {
            prompt.push_str(&format!("\n\n{wheel}"));
            let m = &self.loop_ctl.momentum;
            if m.xp > 0 || m.streak > 0 {
                let bounties = if m.bounties.is_empty() {
                    "none".to_string()
                } else {
                    m.bounties.join(", ")
                };
                prompt.push_str(&format!(
                    "\n- Momentum: {} {} (streak {} · best {} · {} · {} XP · bounties: {bounties})",
                    m.tier.glyph(),
                    m.tier.label(),
                    m.streak,
                    m.best_streak,
                    m.tier.multiplier_text(),
                    m.xp,
                ));
            }
        }
        if self.loop_ctl.podrace || crate::drive::comp_mode::enabled() {
            prompt.push_str(&format!(
                "\n\n{}",
                crate::agent::harness::competition_engineering_contract()
            ));
            let zero_edit_streak = self
                .loop_ctl
                .log
                .iter()
                .rev()
                .take_while(|rec| {
                    !rec.workspace_changed
                        && rec.verified_outcome_actions == 0
                        && rec.novel_outcome_actions == 0
                })
                .count();
            if zero_edit_streak >= 2 {
                prompt.push_str(&format!(
                    "\n\n[PODRACE NO-EDIT BREAKER] Zero workspace edits, verified measurements, or novel build/check outcomes across the last {zero_edit_streak} consecutive iterations. \
                     STOP running passive read-only audits right now: advance the candidate source/proof/model with a concrete edit and verify it against the target gate (do not run throwaway tie replays just to clear this check)."
                ));
            }
        } else if !self.loop_ctl.deli {
            if let Some(rhythm) = builder_rhythm {
                prompt.push_str(&format!(
                    "\n\n{}",
                    crate::drive::labyrinth::search_wheel::render_builder_solving_rhythm(rhythm)
                ));
            }
            prompt.push_str(&format!(
                "\n\n{}",
                crate::agent::harness::autonomous_delivery_contract()
            ));
            if self.loop_ctl.stall_pivots >= 1 {
                prompt.push_str(&format!(
                    "\n\n[LOOP STALL RECOVERY — CLEAN-SLATE RE-ANCHOR] This loop already stalled {} pivot cycle(s) without genuine target progress (auto-pause at {}). \
                     Abandon the dead-end thread and any narrow micro-next-step in STATE.md/CHECKPOINT.md/RUNBOARD.md. Re-read the ORIGINAL operator goal from scratch, pick a genuinely different macro deliverable, edit real target source code, and verify it live.",
                    self.loop_ctl.stall_pivots,
                    if self.loop_ctl.max_stall_pivots > 0 {
                        self.loop_ctl.max_stall_pivots.to_string()
                    } else {
                        "off".to_string()
                    }
                ));
            }
        }
        if self.loop_ctl.hold_streak >= LOOP_HOLD_WARN_ITERS {
            prompt.push_str(&format!(
                "\n\n[LOOP ANTI-HIDING BREAKER — UNDEPLOYED HOLD SPIRAL] The last {} consecutive iterations ended in HOLD / unpreviewed / nothing deployed (auto-pause at {}). \
                 Stacking offline candidate patches, scratch scripts, and math audits is NOT progress and does NOT reset staleness. \
                 Either integrate and verify one concrete change in the real target NOW, or report the exact missing operator approval/blocker instead of burning further iterations on unshipped drafts.",
                self.loop_ctl.hold_streak,
                if self.loop_ctl.max_hold_streak > 0 {
                    self.loop_ctl.max_hold_streak.to_string()
                } else {
                    "off".to_string()
                }
            ));
        }
        if self.loop_ctl.tunnel_streak >= LOOP_TUNNEL_WARN_ITERS {
            prompt.push_str(&format!(
                "\n\n[LOOP SCOPE-GRADUATION / ANTI-MICRO-TWEAK BREAKER] The last {} consecutive iterations were locked on micro-tolerance adjustments or repeating the same narrow sub-problem (auto-pause at {}). \
                 Micro-tweaks, sub-millimeter/sub-unit tolerance chasing, and proliferating v{{N+1}} probes on the same detail do NOT count as progress and do NOT reset staleness. \
                 Re-read the ORIGINAL operator goal (ignore any narrow micro-next-step in STATE.md/CHECKPOINT.md/RUNBOARD.md), graduate or park this detail, and execute the next major unstarted milestone NOW.",
                self.loop_ctl.tunnel_streak,
                if self.loop_ctl.max_tunnel_streak > 0 {
                    self.loop_ctl.max_tunnel_streak.to_string()
                } else {
                    "off".to_string()
                }
            ));
        }
        if self.loop_ctl.ledger_only_streak >= LOOP_LEDGER_ONLY_WARN_ITERS {
            prompt.push_str(&format!(
                "\n\n[LOOP ANTI-SELF-CITATION BREAKER] The last {} consecutive iterations cited only self-authored markdown/handoff/checkpoint/runboard/state notes as evidence. \
                 Writing prose into STATE.md, CHECKPOINT.md, RUNBOARD.md, or README.md and citing it back does NOT count as verified progress. Cite real edited target source code or live execution results.",
                self.loop_ctl.ledger_only_streak
            ));
        }
        if self.loop_ctl.last_candidate_fingerprint.is_some() {
            let zero_code_streak = self
                .loop_ctl
                .log
                .iter()
                .rev()
                .take_while(|rec| !rec.candidate_code_changed)
                .count();
            let anti_spin_threshold = if self.loop_ctl.podrace { 3 } else { 2 };
            if zero_code_streak >= anti_spin_threshold {
                prompt.push_str(&format!(
                    "\n\n[LOOP ANTI-SPIN BREAKER] Zero edits to target source code across the last {zero_code_streak} consecutive iterations (notes, HANDOFF.md, roam/scratch scripts, synthetic micro-probes, and offline proofs do NOT count as progress). \
                     STOP writing scratch probes, offline impossibility essays, or handoff summaries right now: either make a concrete structural edit to the target source and measure it on the real evaluator, OR state bluntly to the operator why the current path/budget is exhausted instead of spinning."
                ));
            }
        }
        // What ranks the learned entries below. The task is often a one-line
        // pointer to a brief, so recent hypotheses and findings carry the topic.
        let harness_query = std::iter::once(prompt.as_str())
            .chain(
                self.loop_ctl
                    .hypotheses
                    .iter()
                    .rev()
                    .take(8)
                    .map(String::as_str),
            )
            .chain(
                self.loop_ctl
                    .findings
                    .iter()
                    .rev()
                    .take(8)
                    .map(String::as_str),
            )
            .collect::<Vec<_>>()
            .join("\n");
        let mut user = ChatMsg::user(prompt);
        user.recovery_context = self.loop_recovery_context_refs();
        let mut conversation = vec![ChatMsg::system(system), user];
        // Research is not an acceptable outcome while the verifier is blocked
        // or a candidate or submission is overdue: the history rides alone.
        let invite = self.loop_ctl.verifier_blocked.is_none()
            && !self.loop_first_candidate_overdue()
            && !self.loop_submission_overdue();
        let rl = self
            .tools
            .rl()
            .loop_context_text(self.tools.current_workspace(), invite);
        if !rl.is_empty() {
            conversation.push(ChatMsg::harness(rl));
        }
        // A campaign may have installed a measured, audited policy since the
        // original session system prompt was built. Fresh loop turns consume it.
        let learned = crate::drive::continual_harness::context_block_for(
            self.tools.current_workspace(),
            &harness_query,
        );
        if !learned.is_empty() {
            conversation.push(ChatMsg::harness(learned));
        }
        conversation
    }

    /// Build a live OpenRSI Search-Wheel strategy directive for podrace / `--comp`
    /// runs from Labyrinth nodes plus the loop's own measured candidate & board
    /// submission receipts, so the 3-stance wheel (`BIG_LEAP_ARCHITECT` ->
    /// `PARETO_COMPOUNDER` -> `SOLO_REPLAY_FINISHER`), Pareto/lagging alerts,
    /// orthogonal lane rotation, and 4-stage clean-slate recovery stay active
    /// even when measurements come through plain shell verifiers.
    pub(crate) fn loop_search_wheel_directive(
        &self,
        workspace: &Path,
        task: &str,
    ) -> Option<String> {
        use crate::drive::labyrinth::search_wheel::{
            EvalPoint, WheelConfig, WheelQuery, analyze_series, extract_eval_points,
            parse_score_and_components, render_podrace_directive,
        };
        if !self.loop_ctl.podrace && !crate::drive::comp_mode::enabled() {
            return None;
        }
        let mut points: Vec<EvalPoint> = Vec::new();
        let mut direction = infer_task_direction(task);
        let mut seen_ids = std::collections::HashSet::new();

        if let Ok(Some(map)) = crate::drive::labyrinth::load(workspace) {
            let root = crate::drive::labyrinth::task_root(task);
            let (lab_points, lab_dir) = extract_eval_points(&map.nodes, Some(&root));
            if !lab_points.is_empty() {
                direction = lab_dir;
                for pt in lab_points {
                    seen_ids.insert(pt.id.clone());
                    points.push(pt);
                }
            }
        }

        for (idx, row) in self.loop_ctl.measured_candidates_log.iter().enumerate() {
            let (parsed_score, components) = row
                .result
                .as_deref()
                .map(parse_score_and_components)
                .unwrap_or_default();
            let Some(score) = row.local_score.or(parsed_score).filter(|s| s.is_finite()) else {
                continue;
            };
            let id = format!("m{}-iter{}", idx + 1, row.iteration);
            if seen_ids.insert(id.clone()) {
                points.push(EvalPoint {
                    id,
                    score,
                    components,
                    idea: row.verifier.command.clone(),
                    evidence_sha256: (!row.verifier.sha256.is_empty())
                        .then(|| row.verifier.sha256.clone()),
                    elapsed_ms: row.elapsed_ms,
                    passed: true,
                });
            }
        }

        for sub in &self.loop_ctl.submission_results {
            let score = sub
                .official_score
                .as_deref()
                .and_then(|s| s.replace(',', "").parse::<f64>().ok())
                .filter(|s| s.is_finite());
            let Some(score) = score else {
                continue;
            };
            let id = format!("sub-{}", sub.submission_id);
            let passed = !matches!(
                sub.status.to_ascii_lowercase().as_str(),
                "rejected" | "failed" | "error" | "invalid"
            );
            if seen_ids.insert(id.clone()) {
                points.push(EvalPoint {
                    id,
                    score,
                    components: std::collections::BTreeMap::new(),
                    idea: format!("submission {} ({})", sub.submission_id, sub.status),
                    evidence_sha256: None,
                    elapsed_ms: None,
                    passed,
                });
            }
        }

        let elapsed_secs = if self.loop_ctl.started_ms > 0 {
            (now_ms().saturating_sub(self.loop_ctl.started_ms) as f64) / 1000.0
        } else {
            0.0
        };
        let rem_secs = (self.loop_ctl.deadline_secs > 0)
            .then(|| (self.loop_ctl.deadline_secs as f64 - elapsed_secs).max(0.0));
        let budget_left_pct = (self.loop_ctl.token_budget > 0).then(|| {
            let used = self.loop_ctl.tokens_spent.min(self.loop_ctl.token_budget) as f64;
            ((self.loop_ctl.token_budget as f64 - used) / self.loop_ctl.token_budget as f64)
                .clamp(0.0, 1.0)
        });
        let pivot = self.loop_ctl.pivot.max(2);
        let lane = 1 + ((self.loop_ctl.stale_count + self.loop_ctl.iteration / 4) % 3);
        let has_measured_series = !points.is_empty();
        let recovery_stage = (self.loop_ctl.stale_count >= pivot
            && (has_measured_series || !self.loop_wall_submission_overdue()))
        .then(|| ((self.loop_ctl.stale_count - pivot) % 4 + 1) as u8);
        let clean_slate = has_measured_series && self.loop_ctl.stale_count > pivot;

        let query = WheelQuery {
            direction: Some(direction),
            lane: Some(lane),
            elapsed_secs: Some(elapsed_secs),
            rem_secs,
            budget_left_pct,
            recovery_stage,
            clean_slate,
            ..WheelQuery::default()
        };
        let report = analyze_series(&points, direction, &query, WheelConfig::default());
        Some(render_podrace_directive(&report))
    }

    /// Test helper for a completed iteration with no tool activity.
    #[cfg(test)]
    pub(crate) fn loop_harvest(&mut self, reply: String) {
        self.loop_harvest_with_tools(reply, ToolStripSnapshot::default());
    }

    /// An inner guard is a pause, not an invitation to buy a fresh turn with
    /// reset counters. Preserve the iteration's evidence without running the
    /// normal success/acceptance/retry ladder. Only explicit resume re-arms it.
    pub(crate) fn loop_harvest_stopped(
        &mut self,
        reply: String,
        tools: ToolStripSnapshot,
        reason: crate::agent::harness::TurnStopReason,
    ) {
        self.loop_account_rl();
        self.clear_partial();
        let visible = self.display_reply(reply.clone());
        self.messages.push(Message::new(Role::Angel, visible));
        apply_reply_with_tools(&mut self.loop_ctl, &reply, &tools);
        self.loop_ctl.retry_after_error = false;
        // The operator reads the pause; the next iteration reads `⠘⠃⠛`.
        let note = format!(
            "inner turn stopped ({}); automatic continuation paused — inspect the retained \
             evidence before `/loop resume`",
            reason.as_str()
        );
        self.loop_ctl.last_error = Some(note.clone());
        self.loop_ctl.last_setback = Some(format!(
            "{} reason={}",
            d45_iteration::TURN_STOPPED,
            reason.as_str()
        ));
        self.loop_finish(LoopStatus::Paused, &note);
    }

    /// Fold a completed loop iteration and its tool evidence into state, then
    /// run the done/stop ladder. Called from `advance()` instead of the normal
    /// turn handling.
    pub(crate) fn loop_harvest_with_tools(&mut self, reply: String, tools: ToolStripSnapshot) {
        self.loop_account_rl();
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.retry_after_error = false;
        // Completed replies retire the active error; its transcript entry remains.
        // apply_reply_with_tools reinstates an error for recognized non-results.
        self.loop_ctl.last_error = None;
        self.clear_partial();
        let visible = self.display_reply(reply.clone());
        self.messages.push(Message::new(Role::Angel, visible));
        if self.loop_ctl.execution_blocker.is_some() {
            // A model reply cannot repair host confinement. Only explicit
            // resume clears this diagnostic and permits another iteration.
            self.loop_ctl.last_error = self.loop_ctl.execution_blocker.clone();
            self.loop_ctl.status = LoopStatus::Paused;
            self.loop_ctl.wake_at = None;
            save(&self.loop_ctl);
            return;
        }
        let before = (
            self.loop_ctl.findings.len(),
            self.loop_ctl.measured_candidates,
            self.loop_ctl.submissions,
        );
        apply_reply_with_tools(&mut self.loop_ctl, &reply, &tools);
        // An iteration that did nothing is not re-fired at once: re-prompting a
        // fresh context that is waiting on something (a submission validating,
        // a job running) only restates status. A steer or a background result
        // wakes the loop early.
        let workspace_changed = self
            .loop_ctl
            .log
            .last()
            .is_some_and(|rec| rec.workspace_changed);
        self.loop_ctl.idle_wait = !self.loop_ctl.deli
            && tools.calls <= LOOP_IDLE_CALLS
            && !workspace_changed
            && before
                == (
                    self.loop_ctl.findings.len(),
                    self.loop_ctl.measured_candidates,
                    self.loop_ctl.submissions,
                );
        // This reply answered every note it was shown or drained mid-turn;
        // notes still queued (typed after the turn stopped draining) are new.
        self.loop_ctl.steer_answered = self
            .loop_ctl
            .steer_notes
            .len()
            .saturating_sub(self.steer_queue.len());
        if self.loop_escalate_blocked_verifier() {
            return;
        }

        // Missing receipts steer the next action; absence of a recognized
        // receipt does not establish that no benchmark command was executed.
        if self.loop_first_candidate_overdue() {
            self.loop_steer_measurement();
        }
        self.loop_note_first_measurement();
        if self.loop_submission_directive_due() {
            self.loop_steer_submission();
        }

        // --- done / stop ladder (cheapest + strongest first) ---
        if let Some(why) = budget_tripped(&self.loop_ctl) {
            self.loop_pause_for_budget(&why);
            return;
        }
        if let Some(why) = anti_churn_pause_reason(&self.loop_ctl) {
            self.loop_ctl.last_error = Some(why.clone());
            self.loop_ctl.last_setback = Some(why.clone());
            self.loop_finish(LoopStatus::Paused, &why);
            return;
        }
        let claims_done = says_done(&reply);
        let min_met = self.loop_ctl.min_findings > 0
            && self.loop_ctl.findings.len() >= self.loop_ctl.min_findings;
        if claims_done || min_met {
            // A self-modification run verifies through the Layer-2 gate — build +
            // tests + regression guard in the worktree — never the model's word.
            if self.loop_ctl.self_edit {
                self.loop_spawn_self_gate();
                return;
            }
            // The pinned command is ground truth; an unverified done claim
            // asks the next iteration for concrete acceptance evidence.
            if let Some(cmd) = self.loop_ctl.accept_cmd.clone() {
                self.loop_spawn_verify(cmd);
                return;
            }
            if min_met {
                self.loop_finish(LoopStatus::Done, "findings goal met");
            } else if claims_done && self.loop_ctl.steer_notes.iter().any(|n| asks_wrap_up(n)) {
                // With no acceptance command, only the operator can end the
                // run: the prompt lets the model close it when a note asks it
                // to wrap up or stop. Before this, \"wrap up\" could not end
                // a loop, which kept re-prompting (bitcoin loop, 2026-09-24).
                // The note itself must ask: any note at all once let a model
                // that took a harness page for the operator end the mlx and
                // cuda loops overnight (2026-10-16).
                self.loop_finish(LoopStatus::Stopped, "wrapped up at the operator's request");
            } else {
                self.loop_ctl.last_setback = Some(d45_iteration::DONE_UNVERIFIED.to_string());
                self.note("loop · unverified done claim; no acceptance command is bound");
                self.loop_ctl.stale_count = self.loop_ctl.stale_count.saturating_add(1);
                self.loop_schedule_next();
            }
            return;
        }
        if stall_limit_reached(&self.loop_ctl)
            && (!self.loop_ctl.podrace
                || self
                    .loop_ctl
                    .stale_count
                    .is_multiple_of(self.loop_ctl.stall_stop))
        {
            self.loop_pivot_after_stall();
            return;
        }
        self.loop_schedule_next();
    }

    /// A stall steers a concrete pivot on the selected route; only an explicit
    /// operator action may change the tier or request a more expensive model.
    fn loop_pivot_after_stall(&mut self) {
        if self.loop_ctl.verifier_failure.is_some() {
            self.loop_schedule_next();
            return;
        }
        self.loop_ctl.stall_pivots = self.loop_ctl.stall_pivots.saturating_add(1);
        break_fake_momentum(&mut self.loop_ctl.momentum);
        if !self.loop_ctl.podrace {
            self.loop_ctl.stale_count = 0;
            if self.loop_ctl.max_stall_pivots > 0
                && self.loop_ctl.stall_pivots >= self.loop_ctl.max_stall_pivots
            {
                let why = format!(
                    "stalled across {} consecutive pivot cycles ({} iterations each) with no real target progress — inspect scope and steer or `/loop resume` explicitly",
                    self.loop_ctl.stall_pivots,
                    self.loop_ctl.stall_stop.max(1)
                );
                self.loop_ctl.last_error = Some(why.clone());
                self.loop_ctl.last_setback = Some(why.clone());
                self.loop_finish(LoopStatus::Paused, &why);
                return;
            }
        }
        if !self.loop_first_candidate_overdue() && !self.loop_submission_overdue() {
            // Information, not an order: the iteration keeps its own line.
            // A stall with research idle routes to the Sloptomizer (`⡪⠊`):
            // suggest, then run its top idea with compare.
            let research_idle = {
                let rl = self.tools.rl();
                rl.loop_enabled() && !rl.research_running()
            };
            let stall = if research_idle {
                crate::agent::harness::book::d2467_research::STALL.cells()
            } else {
                String::new()
            };
            self.loop_ctl.loop_note = Some(if self.loop_ctl.podrace {
                format!("{}{stall}", d45_iteration::PODRACE_STALL.cells())
            } else {
                format!("{}{stall}", d45_iteration::STALLED)
            });
        }
        self.note(
            "loop · stalled — continuing on the selected route with a concrete next-action pivot"
                .to_string(),
        );
        self.loop_schedule_next();
    }

    /// Failed turns use paced continuation, including after inner HTTP retries
    /// are exhausted. An explicit hop horizon remains an ordinary continuation.
    /// Evidence and stall accounting are retained on the selected route.
    pub(crate) fn loop_harvest_error_with_tools(&mut self, err: String, tools: ToolStripSnapshot) {
        self.loop_ctl.awaiting_turn = false;
        let hop_horizon = err.contains("-hop runaway guard");
        self.loop_ctl.retry_after_error = !hop_horizon;
        self.clear_partial();
        if crate::agent::harness::is_execution_blocker(&err) {
            self.loop_ctl.iteration = self.loop_ctl.iteration.saturating_add(1);
            self.loop_ctl.tool_calls_total =
                self.loop_ctl.tool_calls_total.saturating_add(tools.calls);
            self.loop_ctl.tool_errors_total =
                self.loop_ctl.tool_errors_total.saturating_add(tools.errors);
            self.loop_ctl.execution_blocker = Some(err.clone());
            self.loop_ctl.last_error = Some(err.clone());
            self.loop_ctl.last_setback = Some(err.clone());
            self.loop_ctl.retry_after_error = false;
            if let Some(why) = budget_tripped(&self.loop_ctl) {
                self.loop_pause_for_budget(&why);
                return;
            }
            self.loop_ctl.status = LoopStatus::Paused;
            self.loop_ctl.wake_at = None;
            self.note(format!(
                "loop · confinement unavailable; automatic retry disabled: {err}"
            ));
            save(&self.loop_ctl);
            return;
        }
        let session_fault = crate::agent::harness::classify_session_fault(&err);
        let provider_blocked = crate::agent::club::error_requires_provider_action(&err);
        self.loop_ctl.last_error = Some(err.clone());
        self.loop_ctl.last_setback = Some(if self.loop_ctl.podrace && hop_horizon {
            d45_iteration::HOP_HORIZON.to_string()
        } else if let Some(fault) = session_fault {
            crate::agent::harness::deterministic_recovery_note(fault)
        } else {
            format!("{} {err}", d45_iteration::ERRORED)
        });
        self.loop_ctl.iteration += 1;
        self.loop_ctl.tool_calls_total = self.loop_ctl.tool_calls_total.saturating_add(tools.calls);
        self.loop_ctl.tool_errors_total =
            self.loop_ctl.tool_errors_total.saturating_add(tools.errors);
        // A provider/horizon failure does not erase a successful mutation or
        // external outcome already completed in the same turn. Novel receipts
        // and real workspace changes are progress in every loop profile.
        let unhealthy_tools =
            tools.calls >= 4 && tools.errors.saturating_add(tools.incomplete) * 4 >= tools.calls;
        let workspace_changed = observe_workspace_change(&mut self.loop_ctl);
        let candidate_code_changed =
            observe_candidate_code_change(&mut self.loop_ctl, workspace_changed);
        let outcome_progress = if unhealthy_tools {
            0
        } else {
            tools.outcome_actions.len()
        };
        let ignore_untracked_mutations =
            self.loop_ctl.last_candidate_fingerprint.is_some() && !candidate_code_changed;
        let novel_outcome_actions = if unhealthy_tools {
            0
        } else {
            register_filtered_outcome_actions(
                &mut self.loop_ctl,
                &tools.outcome_actions,
                ignore_untracked_mutations,
            )
        };
        // Verified receipts survive an error iteration too: a benchmark that
        // completed in this turn is still a measured candidate, and a failed
        // benchmark/verify/submit action still blocks the verification path.
        register_verified_outcome_actions(&mut self.loop_ctl, &tools.verified_outcome_actions);
        attach_measurement_results(&mut self.loop_ctl, &tools);
        evidence::drain_submission_journal(&mut self.loop_ctl);
        let official_progress = evidence::reconcile_submission_results(&mut self.loop_ctl);
        self.loop_ctl.observe_verifier_failure(&tools);
        if official_progress > 0 {
            self.loop_ctl.stale_count = 0;
            self.loop_ctl.stall_pivots = 0;
        } else if provider_blocked || session_fault.is_some() {
            // Provider configuration and local-session death are not research
            // stalls. The former waits; the latter opens a fresh context.
        } else if self.loop_ctl.podrace || (novel_outcome_actions == 0 && !candidate_code_changed) {
            // As on successful turns, raw execution receipts and arbitrary
            // workspace edits do not establish comparable objective progress.
            self.loop_ctl.stale_count += 1;
        } else {
            self.loop_ctl.stale_count = 0;
            if candidate_code_changed {
                self.loop_ctl.stall_pivots = 0;
            }
        }
        let duplicate_costly_actions =
            register_costly_actions(&mut self.loop_ctl, &tools.costly_actions);
        self.loop_ctl.log.push(LoopIterLog {
            iteration: self.loop_ctl.iteration,
            direction: String::new(),
            new_findings: 0,
            reported_findings: 0,
            unverified_findings: 0,
            tool_calls: tools.calls,
            tool_errors: tools.errors,
            duplicate_costly_actions,
            outcome_progress,
            novel_outcome_actions,
            verified_outcome_actions: tools.verified_outcome_actions.len(),
            workspace_changed,
            candidate_code_changed,
            evidence_review: self
                .loop_ctl
                .iteration
                .is_multiple_of(LOOP_EVIDENCE_REVIEW_INTERVAL),
            stale_count: self.loop_ctl.stale_count,
            ts_ms: now_ms(),
        });
        self.loop_ctl.snapshot_settlement_plan();
        if self.loop_escalate_blocked_verifier() {
            return;
        }
        if self.loop_first_candidate_overdue() {
            self.loop_steer_measurement();
        }
        self.loop_note_first_measurement();
        if self.loop_submission_directive_due() {
            self.loop_steer_submission();
        }
        if provider_blocked {
            self.loop_ctl.last_setback =
                Some(format!("{}\n{err}", d45_iteration::PROVIDER_BLOCKED));
            self.note(format!(
                "loop · provider blocked; retry in at least 60s on the selected route: {err}"
            ));
            self.loop_schedule_next();
            if self.loop_ctl.status == LoopStatus::Running {
                let retry_at = Instant::now() + Duration::from_secs(60);
                self.loop_ctl.wake_at =
                    Some(self.loop_ctl.wake_at.unwrap_or(retry_at).max(retry_at));
                save(&self.loop_ctl);
            }
            return;
        }
        if self.loop_ctl.verifier_failure.is_none() || hop_horizon || session_fault.is_some() {
            if hop_horizon {
                self.note(format!(
                "loop · configured hop horizon rolled into a continuation; campaign remains live: {err}"
            ));
            } else if session_fault.is_some() {
                self.note(format!(
                "loop · teacher-watch recovered a long local session ({}); campaign remains live: {err}",
                session_fault.unwrap().as_str()
            ));
            } else {
                self.note(format!(
                "loop · iteration error (counts as a stall); retry in at least 60s on the selected route: {err}"
            ));
            }
        }
        if let Some(why) = budget_tripped(&self.loop_ctl) {
            self.loop_pause_for_budget(&why);
            return;
        }
        if stall_limit_reached(&self.loop_ctl)
            && (!self.loop_ctl.podrace
                || self
                    .loop_ctl
                    .stale_count
                    .is_multiple_of(self.loop_ctl.stall_stop))
        {
            self.loop_pivot_after_stall();
            return;
        }
        self.loop_schedule_next();
    }

    /// Drain a pending off-thread result (verify / approval). Called each frame
    /// from `advance()` when no turn is in flight.
    pub(crate) fn loop_drain_pending(&mut self) {
        let Some(pending) = self.loop_pending.take() else {
            return;
        };
        match pending {
            LoopPending::RetiredBaseline(rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.loop_pending = Some(LoopPending::RetiredBaseline(rx));
                }
                Ok(_) | Err(TryRecvError::Disconnected) => {
                    self.note("loop worker drained — verifier slot released".to_string());
                }
            },
            LoopPending::RetiredVerify(rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.loop_pending = Some(LoopPending::RetiredVerify(rx));
                }
                Ok(_) | Err(TryRecvError::Disconnected) => {
                    self.note("loop worker drained — verifier slot released".to_string());
                }
            },
            LoopPending::Baseline(rx, resume_to) => match rx.try_recv() {
                Ok(n) => {
                    self.loop_ctl.baseline_passed = Some(n);
                    self.note(format!(
                        "loop · baseline captured: {n} passing test(s) — a later green below \
                         this is a regression"
                    ));
                    self.loop_resume_after_baseline(resume_to);
                }
                Err(TryRecvError::Empty) => {
                    self.loop_pending = Some(LoopPending::Baseline(rx, resume_to))
                }
                Err(TryRecvError::Disconnected) => {
                    // Losing a receiver must not silently remove the regression
                    // baseline. Retry capture through the ordinary single-flight gate.
                    self.loop_ctl.baseline_resume_to = Some(resume_to);
                    self.loop_ctl.baseline_passed = None;
                    self.loop_ctl.last_error = Some("baseline worker died".to_string());
                    self.loop_ctl.last_setback = Some(d45_iteration::BASELINE_DIED.to_string());
                    if let Some(why) = budget_tripped(&self.loop_ctl) {
                        self.loop_pause_for_budget(&why);
                    } else {
                        self.loop_ctl.status = LoopStatus::Baselining;
                        self.loop_ctl.wake_at = Some(Instant::now() + Duration::from_secs(60));
                        self.note("loop · baseline worker died; retry capture in 60s".to_string());
                        save(&self.loop_ctl);
                    }
                }
            },
            LoopPending::Verify(rx) => {
                match rx.try_recv() {
                    Ok(res) => {
                        if let Some(run) = self.loop_ctl.pending_acceptance.take() {
                            let still_current = self.loop_ctl.accept_cmd.as_deref()
                                == Some(run.command.as_str())
                                && acceptance_config_identity(self.loop_ctl.baseline_passed)
                                    == run.config_identity;
                            if !still_current {
                                self.loop_ctl.last_failed_acceptance = None;
                                self.note(
                                "loop · discarded a stale acceptance result after the predicate/configuration changed"
                                    .to_string(),
                            );
                                self.loop_schedule_next();
                                return;
                            }
                            let workspace =
                                self.loop_ctl.workspace.clone().unwrap_or_else(|| {
                                    self.tools.current_workspace().to_path_buf()
                                });
                            record_acceptance_result(&mut self.loop_ctl, run, &res, &workspace);
                        }
                        self.loop_apply_verify_result(res, false);
                    }
                    Err(TryRecvError::Empty) => self.loop_pending = Some(LoopPending::Verify(rx)),
                    Err(TryRecvError::Disconnected) => {
                        self.loop_ctl.pending_acceptance = None;
                        let error = "verify worker died";
                        self.loop_ctl.last_error = Some(error.to_string());
                        self.loop_ctl.last_setback = Some(d45_iteration::VERIFY_DIED.to_string());
                        self.note("loop · verify worker died; retry in at least 60s on the selected route".to_string());
                        self.loop_schedule_next();
                        if self.loop_ctl.status == LoopStatus::Running {
                            let retry_at = Instant::now() + Duration::from_secs(60);
                            self.loop_ctl.wake_at =
                                Some(self.loop_ctl.wake_at.unwrap_or(retry_at).max(retry_at));
                            save(&self.loop_ctl);
                        }
                    }
                }
            }
            LoopPending::Approval(rx) => match rx.try_recv() {
                Ok(Decision::Deny) => {
                    self.loop_ctl.sota_declined = true;
                    self.note(
                        "loop · SOTA escalation denied — continuing on the selected route"
                            .to_string(),
                    );
                    self.loop_schedule_next();
                }
                Ok(_) => {
                    self.loop_ctl.tier = EscalationTier::Sota;
                    self.loop_ctl.stale_count = 0; // fresh stall budget for the new tier
                    self.note(
                        "loop · SOTA escalation approved — bringing in the SOTA model".to_string(),
                    );
                    self.loop_schedule_next();
                }
                Err(TryRecvError::Empty) => self.loop_pending = Some(LoopPending::Approval(rx)),
                Err(TryRecvError::Disconnected) => self.loop_schedule_next(),
            },
            LoopPending::SelfIntegrate(rx) => match rx.try_recv() {
                Ok(Decision::Deny) => {
                    let branch = self.loop_ctl.self_branch.clone().unwrap_or_default();
                    self.self_restore_workspace();
                    self.loop_finish(
                        LoopStatus::Done,
                        &format!(
                            "gate green — branch {branch} kept unmerged; /self integrate to \
                             merge later, /self discard to drop it"
                        ),
                    );
                }
                Ok(_) => self.self_integrate_now(),
                Err(TryRecvError::Empty) => {
                    self.loop_pending = Some(LoopPending::SelfIntegrate(rx))
                }
                Err(TryRecvError::Disconnected) => self.loop_finish(
                    LoopStatus::Paused,
                    "integration approval lost — /self integrate to retry",
                ),
            },
        }
    }

    fn loop_apply_verify_result(&mut self, res: VerifyResult, reused_red: bool) {
        // The RL loop and the Sloptomizer are one learner: a verdict this
        // command actually produced, on the direction the iteration named,
        // becomes an observation in the learning scope loop_research reads.
        // A replayed receipt is not a new measurement.
        if !reused_red
            && let (Some(receipt), Some(idea)) =
                (&res.receipt, self.loop_ctl.iteration_direction.as_deref())
        {
            let workspace = self.tools.current_workspace().to_path_buf();
            let _ = self.tools.rl().observe_loop_verdict(
                &workspace,
                self.loop_ctl.iteration,
                idea,
                res.passed,
                receipt,
            );
        }
        if res.passed {
            if self.loop_ctl.self_edit {
                // The Layer-2 invariant: a green gate never reaches the live
                // tree without the operator's keystroke.
                self.self_request_integrate(&res.summary);
            } else {
                self.loop_finish(LoopStatus::Done, &format!("verified — {}", res.summary));
            }
            return;
        }

        if reused_red {
            self.note(format!(
                "loop · unchanged-red acceptance receipt replayed; process not spawned ({}) — continuing",
                res.summary
            ));
        } else {
            self.note(format!(
                "loop · acceptance check failed ({}) — continuing",
                res.summary
            ));
        }
        let mut setback = if reused_red {
            format!("{} {}", l_loops::UNCHANGED_RED, res.summary)
        } else {
            format!("{} {}", d45_iteration::ACCEPT_FAILED, res.summary)
        };
        if !res.detail.is_empty() {
            setback.push('\n');
            setback.push_str(&res.detail);
        }
        self.loop_ctl.last_setback = Some(setback);
        self.loop_ctl.stale_count = self.loop_ctl.stale_count.saturating_add(1);
        self.loop_schedule_next();
    }

    /// Bounded `git diff --stat` of the loop's workspace since the run started
    /// (uncommitted-vs-HEAD when no start rev was captured — a resumed old
    /// run). `None` outside a git repo or when nothing changed. One fast git
    /// call per iteration arm — never on the render path.
    /// Findings from `skip` on, each with when it was admitted.
    fn loop_stamped_findings(&self, skip: usize) -> Vec<String> {
        let now = brief::now_secs();
        self.loop_ctl.findings[skip..]
            .iter()
            .enumerate()
            .map(
                |(offset, finding)| match self.loop_ctl.finding_stamps.get(skip + offset) {
                    Some(stamp) if stamp.at_ms > 0 => format!(
                        "{finding} (iteration {}, {})",
                        stamp.iteration,
                        brief::age(now, stamp.at_ms / 1000)
                    ),
                    _ => finding.clone(),
                },
            )
            .collect()
    }

    /// The run's measured candidates and submissions, newest first, with
    /// their results: the iteration's own benchmark history.
    fn loop_measurement_ledger(&self) -> Option<String> {
        const SHOWN: usize = 10;
        let now = brief::now_secs();
        let mut rows: Vec<(u64, String)> = Vec::new();
        for row in &self.loop_ctl.measured_candidates_log {
            let at: u64 = row.utc.parse().unwrap_or(0);
            let command = row
                .verifier
                .command
                .strip_prefix("measured:")
                .unwrap_or(&row.verifier.command);
            let took = row
                .elapsed_ms
                .map(|ms| format!(", took {}s", ms / 1000))
                .unwrap_or_default();
            let result = row.result.as_deref().unwrap_or("result not recorded");
            rows.push((
                at,
                format!(
                    "- iteration {}, {}: measured `{command}`{took} → {result}",
                    row.iteration,
                    brief::age(now, at)
                ),
            ));
        }
        for row in &self.loop_ctl.submissions_log {
            let at: u64 = row.utc.parse().unwrap_or(0);
            let response = row.platform_response_excerpt.trim();
            let response = if response.is_empty() {
                String::new()
            } else {
                format!(": {}", response.chars().take(200).collect::<String>())
            };
            rows.push((
                at,
                format!(
                    "- iteration {}, {}: submitted with {} → {}{response}",
                    row.iteration,
                    brief::age(now, at),
                    row.tool,
                    row.outcome
                ),
            ));
        }
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.0));
        let total = rows.len();
        let mut out: Vec<String> = rows.into_iter().take(SHOWN).map(|(_, row)| row).collect();
        if total > SHOWN {
            out.push(format!(
                "- … {} earlier rows are in the loop state file",
                total - SHOWN
            ));
        }
        Some(out.join("\n"))
    }

    /// Gather the project brief off-thread and hold the run's first
    /// iteration for it, at most `BRIEF_WAIT_SECS`, so the run starts
    /// oriented. A refresh (every `BRIEF_REFRESH_MS`) never holds an iteration.
    fn loop_brief_ready(&mut self) -> bool {
        if !brief::enabled() {
            return true;
        }
        if let Some(job) = &self.loop_brief_job {
            match job.rx.try_recv() {
                Ok(text) => {
                    if job.loop_id == self.loop_ctl.id {
                        self.loop_ctl.brief = Some(text);
                        self.loop_ctl.brief_ms = now_ms();
                        save(&self.loop_ctl);
                    }
                    self.loop_brief_job = None;
                }
                Err(TryRecvError::Empty) if job.loop_id == self.loop_ctl.id => {
                    return self.loop_ctl.brief.is_some()
                        || job.started.elapsed() >= Duration::from_secs(brief::BRIEF_WAIT_SECS);
                }
                // A job for an earlier run, or one that died: let it go.
                Err(_) => self.loop_brief_job = None,
            }
        }
        if now_ms().saturating_sub(self.loop_ctl.brief_ms) < brief::BRIEF_REFRESH_MS {
            return true;
        }
        // Stamp the attempt so a failed gather is not retried every tick.
        self.loop_ctl.brief_ms = now_ms();
        let workspace = self
            .loop_ctl
            .workspace
            .clone()
            .unwrap_or_else(|| self.tools.current_workspace().to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("loop-brief".into())
            .spawn(move || {
                let _ = tx.send(brief::gather(&workspace));
            });
        if spawned.is_err() {
            return true;
        }
        self.loop_brief_job = Some(BriefJob {
            loop_id: self.loop_ctl.id.clone(),
            rx,
            started: Instant::now(),
        });
        self.loop_ctl.brief.is_some()
    }

    fn loop_workspace_diff(&self) -> Option<String> {
        let ws = self
            .loop_ctl
            .workspace
            .clone()
            .unwrap_or_else(|| self.tools.current_workspace().to_path_buf());
        let rev = self.loop_ctl.start_rev.as_deref().unwrap_or("HEAD");
        if ws.join(".git").exists() {
            let stat = crate::platform::workspace_store::capture_repo_probe(
                "git",
                &["diff", "--stat", rev],
                &ws,
                5,
            )?;
            let stat = stat.trim_end();
            if stat.is_empty() {
                return None;
            }
            return Some(clip_diff_stat(stat, 24));
        }
        // Wrapper workspaces containing nested Git repos: surface nested Git
        // repo diffs so the loop sees whether real source code or only
        // notes/README files changed.
        let nested = crate::agent::harness::nested_git_repos(&ws);
        if nested.is_empty() {
            return None;
        }
        let mut sections = Vec::new();
        for (name, repo_path) in &nested {
            let repo_rev = if nested.len() == 1 { rev } else { "HEAD" };
            let stat = crate::platform::workspace_store::capture_repo_probe(
                "git",
                &["diff", "--stat", repo_rev],
                repo_path,
                5,
            )
            .or_else(|| {
                crate::platform::workspace_store::capture_repo_probe(
                    "git",
                    &["diff", "--stat", "HEAD"],
                    repo_path,
                    5,
                )
            });
            if let Some(stat) = stat {
                let stat = stat.trim_end();
                if !stat.is_empty() {
                    sections.push(format!("[{name}/]\n{stat}"));
                }
            }
        }
        if sections.is_empty() {
            None
        } else {
            Some(clip_diff_stat(&sections.join("\n"), 24))
        }
    }

    /// Capture through the same command path used at initial launch. A saved
    /// intent survives a crash or explicit pause while this receiver is live.
    fn loop_spawn_baseline(&mut self, cmd: String, resume_to: LoopStatus) {
        self.loop_ctl.status = LoopStatus::Baselining;
        self.loop_ctl.baseline_resume_to = Some(resume_to);
        self.loop_ctl.baseline_passed = None;
        if self.thinking.is_some()
            || self.bg_job.is_some()
            || self.pending_turn.is_some()
            || self.loop_pending.is_some()
        {
            // Starting a new loop must not race an existing foreground owner.
            // Preserve capture intent and any accepted manual turn; the ordinary
            // idle path will retry baseline admission when those owners settle.
            self.loop_ctl.wake_at = Some(Instant::now());
            save(&self.loop_ctl);
            self.note("loop · baseline queued until existing work drains".to_string());
            return;
        }
        self.loop_ctl.wake_at = None;
        self.note(format!("loop · capturing pre-edit baseline: `{cmd}`"));
        let ws = self
            .loop_ctl
            .workspace
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        save(&self.loop_ctl);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(count_passed_in(&cmd, &ws));
        });
        self.loop_pending = Some(LoopPending::Baseline(rx, resume_to));
    }

    /// Restore the run once a baseline capture lands: back to `Running` arms
    /// the next iteration; any other prior status (a re-pin while Paused) is
    /// restored as-is — the capture must never un-park a run by side effect.
    fn loop_resume_after_baseline(&mut self, resume_to: LoopStatus) {
        self.loop_ctl.baseline_resume_to = None;
        if resume_to == LoopStatus::Running {
            self.loop_schedule_next();
        } else {
            self.loop_ctl.status = resume_to;
            save(&self.loop_ctl);
        }
    }

    /// Esc on a running loop parks it (Paused) and abandons the in-flight
    /// iteration. Resumable via `/loop resume`.
    pub(crate) fn loop_on_interrupt(&mut self) {
        if !self.loop_active() {
            return;
        }
        self.loop_cancel_inflight();
        self.loop_ctl.status = LoopStatus::Paused;
        self.loop_ctl.wake_at = None;
        save(&self.loop_ctl);
        self.start_lifecycle_ceremony(
            crate::ui::viz::lifecycle_viz::CeremonyKind::LoopPaused,
            self.loop_task_text(),
        );
        self.note(
            "loop paused (interrupt) — current iteration abandoned; /loop resume to continue"
                .to_string(),
        );
    }

    fn loop_schedule_next(&mut self) {
        let idle = std::mem::take(&mut self.loop_ctl.idle_wait);
        // All continuation paths, including blockers and red acceptance,
        // honor real campaign caps before they can arm another attempt.
        if let Some(why) = budget_tripped(&self.loop_ctl) {
            self.loop_pause_for_budget(&why);
            return;
        }
        self.loop_ctl.status = LoopStatus::Running;
        self.loop_ctl.cycle_started_ms = None;
        // Defense in depth against the `Instant + Duration` overflow panic: even
        // if a large `interval_secs` reached here from some path other than
        // `parse_interval` (which now clamps), `checked_add` degrades to a
        // far-future wake instead of tearing down the UI thread.
        let retry_floor = if self.loop_ctl.retry_after_error {
            60
        } else if idle {
            LOOP_IDLE_WAIT_SECS
        } else {
            0
        };
        let interval = Duration::from_secs(
            self.loop_ctl
                .interval_secs
                .min(MAX_LOOP_INTERVAL_SECS)
                .max(retry_floor),
        );
        self.loop_ctl.wake_at = Some(
            Instant::now()
                .checked_add(interval)
                .unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)),
        );
        self.loop_ctl.updated_ms = now_ms();
        save(&self.loop_ctl);
    }

    /// Cheap liveness heartbeat for an in-flight iteration: a 90-minute turn
    /// used to leave `updated_ms` frozen at its launch value, so anyone tailing
    /// `~/.angelX/loops/<ws>.json` saw a dead loop. At most once a minute,
    /// refresh `updated_ms` and publish the live tool-call count. The projection
    /// goes into the persisted copy only — the in-memory counters stay exactly
    /// as the iteration-boundary harvest expects them, so no call is ever
    /// counted twice and no loop decision reads this file.
    pub(crate) fn loop_heartbeat(&mut self) {
        if self.loop_ctl.status != LoopStatus::Running || !self.loop_ctl.awaiting_turn {
            return;
        }
        let now = now_ms();
        if now.saturating_sub(self.loop_ctl.updated_ms) < LOOP_HEARTBEAT_MS {
            return;
        }
        self.loop_ctl.updated_ms = now;
        // Publish the live tool-call count and in-flight token spend without
        // touching the in-memory counters the turn-end / iteration-boundary
        // harvest settles into (zero double count).
        let settled_tools = self.loop_ctl.tool_calls_total;
        let settled_tokens = self.loop_ctl.tokens.clone();
        let settled_spent = self.loop_ctl.tokens_spent;
        let settled_est = self.loop_ctl.iteration_input_estimate;
        let settled_reported = self.loop_ctl.iteration_spend_reported;
        self.loop_ctl.tool_calls_total =
            settled_tools.saturating_add(self.tool_strip.snapshot().calls);
        if let Some(thinking) = self.thinking.as_ref()
            && let Some(club) = thinking.club.as_ref()
            && let Some(before) = thinking.spawn_usage.get().copied()
        {
            let before_usage = before.usage_before.unwrap_or_default();
            if let Some(after) = club
                .token_usage()
                .filter(|after| after.turns > before_usage.turns)
            {
                let input = after.total_input.saturating_sub(before_usage.total_input);
                let output = after.total_output.saturating_sub(before_usage.total_output);
                let cache_read = club
                    .cache_usage()
                    .read_input_tokens
                    .saturating_sub(before.cache_before.read_input_tokens);
                self.loop_ctl.settle_turn_spend(input, cache_read, output);
            }
        }
        save(&self.loop_ctl);
        self.loop_ctl.tool_calls_total = settled_tools;
        self.loop_ctl.tokens = settled_tokens;
        self.loop_ctl.tokens_spent = settled_spent;
        self.loop_ctl.iteration_input_estimate = settled_est;
        self.loop_ctl.iteration_spend_reported = settled_reported;
    }

    pub(crate) fn loop_finish(&mut self, status: LoopStatus, reason: &str) {
        let _ = self.loop_finish_with_checkpoint(status, reason);
    }

    fn loop_finish_with_checkpoint(
        &mut self,
        status: LoopStatus,
        reason: &str,
    ) -> Result<Option<String>, String> {
        self.tools.rl().end_loop();
        self.loop_account_rl();
        self.loop_ctl.status = status;
        self.loop_ctl.wake_at = None;
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.cycle_started_ms = None;
        self.loop_ctl.updated_ms = now_ms();
        self.loop_retire_pending();
        self.loop_ctl.pending_acceptance = None;
        let checkpoint = save_checkpoint(&self.loop_ctl);
        let label = match status {
            LoopStatus::Done => "done",
            LoopStatus::Paused => "paused",
            LoopStatus::Stopped => "stopped",
            LoopStatus::Failed => "failed",
            _ => "ended",
        };
        self.note(format!(
            "loop {label}: {} iteration(s), {} finding(s) — {reason}",
            self.loop_ctl.iteration,
            self.loop_ctl.findings.len()
        ));
        let kind = match status {
            LoopStatus::Done => crate::ui::viz::lifecycle_viz::CeremonyKind::LoopDone,
            LoopStatus::Paused => crate::ui::viz::lifecycle_viz::CeremonyKind::LoopPaused,
            LoopStatus::Stopped => crate::ui::viz::lifecycle_viz::CeremonyKind::LoopStopped,
            LoopStatus::Failed => crate::ui::viz::lifecycle_viz::CeremonyKind::LoopFailed,
            _ => crate::ui::viz::lifecycle_viz::CeremonyKind::LoopStopped,
        };
        self.start_lifecycle_ceremony(kind, self.loop_task_text());
        checkpoint
    }

    fn loop_pause_for_budget(&mut self, why: &str) {
        if budget_tripped(&self.loop_ctl).is_none() {
            return;
        }
        self.loop_ctl.paused_for_cap = true;
        self.loop_finish(
            LoopStatus::Paused,
            &format!(
                "operator budget reached: {why}; `/loop endless` clears all caps and resumes, or raise the cap then `/loop resume`"
            ),
        );
    }

    /// Podrace first-candidate clock: the run registered `first_candidate_iters`
    /// or more iterations without a single verified measured candidate.
    fn loop_first_candidate_overdue(&self) -> bool {
        self.loop_ctl.podrace
            && self.loop_ctl.first_candidate_iters > 0
            && self.loop_ctl.iteration >= self.loop_ctl.first_candidate_iters
            && self.loop_ctl.measured_candidates == 0
    }

    /// Pin the iteration of the first measured candidate since the last
    /// submission (the submission clock starts there). Each new submission
    /// re-arms the clock instead of retiring it for the rest of the run.
    fn loop_note_first_measurement(&mut self) {
        let st = &mut self.loop_ctl;
        if st.submissions > st.submissions_seen {
            st.submissions_seen = st.submissions;
            st.measured_at_submission = st.measured_candidates;
            st.first_measured_iteration = None;
            st.last_submission_ms = now_ms();
            st.dry_runs_since_submission = 0;
        }
        if st.measured_candidates > st.measured_at_submission
            && st.first_measured_iteration.is_none()
        {
            st.first_measured_iteration = Some(st.iteration);
        }
    }

    /// Wall-clock seconds since loop start or the most recent live submission;
    /// `None` when the wall-clock submission SLA is disabled or unanchored.
    fn loop_secs_since_last_submission(&self) -> Option<u64> {
        let st = &self.loop_ctl;
        if !st.podrace || st.submission_sla_secs == 0 || st.iteration == 0 {
            return None;
        }
        let anchor = if st.last_submission_ms > 0 {
            st.last_submission_ms
        } else {
            st.started_ms
        };
        if anchor == 0 {
            return None;
        }
        Some(now_ms().saturating_sub(anchor) / 1_000)
    }

    fn loop_wall_submission_overdue(&self) -> bool {
        self.loop_secs_since_last_submission()
            .is_some_and(|secs| secs >= self.loop_ctl.submission_sla_secs)
    }

    fn loop_dry_run_stall(&self) -> bool {
        self.loop_ctl.podrace
            && self.loop_ctl.dry_run_limit > 0
            && self.loop_ctl.dry_runs_since_submission >= self.loop_ctl.dry_run_limit
    }

    /// Iterations since the first measured candidate that no submission has
    /// followed yet; `None` when the clock is not running.
    fn loop_iters_since_first_measurement(&self) -> Option<usize> {
        let first = self.loop_ctl.first_measured_iteration?;
        (self.loop_ctl.podrace
            && self.loop_ctl.first_submission_iters > 0
            && self.loop_ctl.measured_candidates > self.loop_ctl.measured_at_submission)
            .then(|| self.loop_ctl.iteration.saturating_sub(first))
    }

    /// Podrace submission clock, first stage: the directive rides first.
    fn loop_submission_overdue(&self) -> bool {
        self.loop_iters_since_first_measurement()
            .is_some_and(|since| since >= self.loop_ctl.first_submission_iters)
            || self.loop_wall_submission_overdue()
            || self.loop_dry_run_stall()
    }

    /// Podrace submission clock, second stage: measured but never submitted
    /// for twice the threshold, repeated `--dry-run` without submitting, or
    /// wall-clock SLA exceeded — reinforce the next-action directive.
    fn loop_submission_directive_due(&self) -> bool {
        self.loop_iters_since_first_measurement()
            .is_some_and(|since| since >= self.loop_ctl.first_submission_iters.saturating_mul(2))
            || self.loop_wall_submission_overdue()
            || self.loop_dry_run_stall()
    }

    fn loop_steer_submission(&mut self) {
        let since = self.loop_iters_since_first_measurement().unwrap_or(0);
        let measured = self.loop_ctl.measured_candidates;
        let dry_runs = self.loop_ctl.dry_runs_since_submission;
        let elapsed_min = self
            .loop_secs_since_last_submission()
            .map(|secs| secs / 60)
            .unwrap_or(0);
        let mut detail = format!(
            "{} measured={measured} since={since}",
            d45_iteration::SUBMIT_DUE
        );
        if self.loop_dry_run_stall() {
            detail.push_str(&format!(" dry_runs={dry_runs}"));
        }
        if self.loop_wall_submission_overdue() {
            detail.push_str(&format!(" elapsed_min={elapsed_min}"));
        }
        self.loop_ctl.last_setback = Some(detail);
        // The operator's line states the facts; the directive is `⠘⠁⠋`.
        if self.loop_dry_run_stall() {
            self.note(format!(
                "loop · {dry_runs} submit --dry-run call(s) with no live submission — ship or pivot"
            ));
        } else if self.loop_wall_submission_overdue()
            && measured <= self.loop_ctl.measured_at_submission
        {
            self.note(format!(
                "loop · {elapsed_min}m since last submission with 0 new local verifier receipts — ship on fast component/build gates"
            ));
        } else {
            self.note(format!(
                "loop · {measured} measured candidate(s) and no submission in the {since} iterations \
                 since the first measurement"
            ));
        }
    }

    /// Preserve the missing-receipt diagnostic and steer a real measurement
    /// without interpreting an unrecognized command as absent execution.
    fn loop_steer_measurement(&mut self) {
        if self.loop_ctl.verifier_failure.is_some() {
            return;
        }
        // Information, not an interrupt: an iteration still mapping the
        // problem is told where it stands and how to record a candidate, and
        // keeps its research. The old wording rode the setback slot ("address
        // the cause below first") and pulled a pinning loop off its study
        // every round from the third (2026-09-24). Its words are
        // `⠘⠑`; a blocked attempt's diagnostic rides below the route.
        let iterations = self.loop_ctl.iteration;
        let (note, blocked) = match self.loop_ctl.verifier_blocked.as_deref() {
            Some(why) => (
                format!(
                    "{} iterations={iterations}\n{why}",
                    d45_iteration::FIRST_CANDIDATE.cells()
                ),
                format!(" · last measurement attempt blocked: {why}"),
            ),
            None => (
                format!("{} iterations={iterations}", d45_iteration::NO_CANDIDATE),
                String::new(),
            ),
        };
        self.loop_ctl.loop_note = Some(note);
        self.note(format!(
            "loop · no measured candidate yet after {iterations} iterations{blocked}"
        ));
    }

    fn loop_escalate_blocked_verifier(&mut self) -> bool {
        let Some(failure) = self.loop_ctl.verifier_failure.clone() else {
            return false;
        };
        let count = self.loop_ctl.blocked_repeat_count;
        let note = format!("loop · verification blocked — {}", failure.diagnostic());
        self.loop_verifier_notice(&note, count);
        // The prompt already delivered this evidence. Do not re-add it as a
        // setback on every continuation (including model-only blocked replies).
        self.loop_ctl.last_setback = None;
        // Repeated blocked iterations produce an escalation record and a
        // recovery instruction. They pause only when the operator explicitly
        // configures ANGEL_LOOP_BLOCKED_REPEAT_LIMIT.
        let limit_explicit = std::env::var_os("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT").is_some();
        let limit = env_usize("ANGEL_LOOP_BLOCKED_REPEAT_LIMIT", 3);
        if limit == 0 || count < limit {
            return false;
        }
        let workspace = self
            .loop_ctl
            .workspace
            .as_deref()
            .unwrap_or_else(|| self.tools.current_workspace());
        let reason = format!(
            "verifier_blocked_repeat: iterations {}–{} ({} identical blocked iterations)\n{}\nrun {} in {}; /loop resume after it exits 0",
            self.loop_ctl.blocked_first_iteration,
            self.loop_ctl.iteration,
            count,
            failure.diagnostic(),
            failure.command,
            crate::platform::secrets::redact_str(&workspace.display().to_string())
        );
        self.loop_ctl.escalations.push(serde_json::json!({
            "kind": "verifier_blocked_repeat", "iteration_start": self.loop_ctl.blocked_first_iteration,
            "iteration_end": self.loop_ctl.iteration, "failure_digest": failure.failure_digest,
            "diagnostic": reason, "ts_ms": now_ms()
        }));
        crate::agent::harness::note_escalation(self.loop_ctl.iteration, "verifier_blocked_repeat");
        if limit_explicit {
            self.loop_finish(LoopStatus::Paused, &reason);
            return true;
        }
        // Degrade + notify + continue: the next prompt carries the concrete instruction, the
        // repeat count restarts so a further run of the same failure escalates again.
        let diag: String = failure.diagnostic().chars().take(400).collect();
        self.loop_ctl.last_setback = Some(format!(
            "{} count={count}\n{diag}",
            l_loops::BLOCKED_REPEAT.cells()
        ));
        self.loop_ctl.blocked_repeat_count = 0;
        self.loop_ctl.blocked_prompt_digest = None;
        self.note(format!(
            "loop · verification blocked {count}× identically — escalated to the model, continuing (set ANGEL_LOOP_BLOCKED_REPEAT_LIMIT to pause instead)"
        ));
        false
    }

    /// Pause for a goal-side gate (round budget, blocked, done, paused).
    /// The recovery advice is goal-shaped: raise the objective's budget or
    /// re-arm it, then resume the loop.
    fn loop_pause_for_goal_gate(&mut self, why: &str) {
        self.loop_finish(
            LoopStatus::Paused,
            &format!(
                "{why}; /goal rounds <N> to raise the budget (or /goal resume after a blocker), then /loop resume"
            ),
        );
    }

    /// A done-claim on a `/self` run: run the Layer-2 gate — `cargo build` +
    /// `cargo test` + the pass-count regression guard — in the run's pinned
    /// worktree, off-thread. The gate is hard-coded (not an env-swappable
    /// command): a self-edit's admissibility must not be redefinable by the
    /// model or the environment mid-run.
    pub(crate) fn loop_spawn_self_gate(&mut self) {
        if self.loop_pending.is_some() {
            self.note("loop · existing verifier work must drain before another action".to_string());
            return;
        }
        self.loop_ctl.status = LoopStatus::Verifying;
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.pending_acceptance = None;
        if self.loop_ctl.cycle_started_ms.is_none() {
            self.loop_ctl.cycle_started_ms = Some(now_ms());
        }
        self.note("self · running the Layer-2 gate: cargo build + cargo test …".to_string());
        let baseline = self.loop_ctl.baseline_passed;
        // The run's pinned worktree, not the tools' current root — a later
        // `/self integrate` may run after the workspace was restored.
        let workspace = self
            .loop_ctl
            .workspace
            .clone()
            .unwrap_or_else(|| self.tools.current_workspace().to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (v, detail) =
                crate::agent::tools::self_model::run_self_gate_with_baseline(&workspace, baseline);
            let _ = tx.send(VerifyResult {
                passed: v.passed,
                summary: v.summary,
                detail,
                receipt: None,
            });
        });
        self.loop_pending = Some(LoopPending::Verify(rx));
        save(&self.loop_ctl);
    }

    fn loop_spawn_verify(&mut self, cmd: String) {
        if self.loop_pending.is_some() {
            self.note("loop · existing verifier work must drain before another action".to_string());
            return;
        }
        // Use the loop's pinned workspace. `/cd` detaches project-scoped loop
        // state, but this also keeps verification and its memo key aligned if
        // the live tool registry changes during a callback boundary.
        let workspace = self
            .loop_ctl
            .workspace
            .clone()
            .unwrap_or_else(|| self.tools.current_workspace().to_path_buf());
        match prepare_acceptance_gate(&mut self.loop_ctl, &cmd, &workspace) {
            AcceptanceGatePlan::Replay(result) => {
                self.loop_ctl.pending_acceptance = None;
                self.loop_apply_verify_result(result, true);
                return;
            }
            AcceptanceGatePlan::Execute(run) => {
                self.loop_ctl.pending_acceptance = Some(run);
            }
        }
        self.loop_ctl.status = LoopStatus::Verifying;
        self.loop_ctl.awaiting_turn = false;
        if self.loop_ctl.cycle_started_ms.is_none() {
            self.loop_ctl.cycle_started_ms = Some(now_ms());
        }
        self.note(format!("loop · verifying acceptance: `{cmd}`"));
        let baseline = self.loop_ctl.baseline_passed;
        let subject = format!(
            "loop_id={}:{}\niteration={}\ntask={}:{}",
            self.loop_ctl.id.len(),
            self.loop_ctl.id,
            self.loop_ctl.iteration,
            self.loop_ctl.task.len(),
            self.loop_ctl.task,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run_accept_cmd(&cmd, baseline, &workspace, &subject));
        });
        self.loop_pending = Some(LoopPending::Verify(rx));
        save(&self.loop_ctl);
    }

    fn loop_request_sota(&mut self) {
        if self.loop_pending.is_some() {
            self.note("loop · existing verifier work must drain before another action".to_string());
            return;
        }
        if self.pending_approval.is_some() {
            return; // a modal is already up; we'll retry on a later frame
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let seat = self
            .loop_sota_club()
            .map(|c| c.label().to_string())
            .unwrap_or_else(|| "SOTA".to_string());
        let prompt = format!(
            "loop stalled after {} iteration(s) — switch to SOTA seat `{seat}` \
             (ChatGPT-OAuth/Codex or other metered link)? This is a paid mode switch. \
             (y approve · a approve-all · n deny)",
            self.loop_ctl.iteration
        );
        self.pending_approval = Some(crate::PendingApproval {
            prompt,
            scope_label: None,
            reply: tx,
        });
        self.loop_pending = Some(LoopPending::Approval(rx));
        self.loop_ctl.status = LoopStatus::AwaitingApproval;
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.cycle_started_ms = None;
        save(&self.loop_ctl);
        self.start_lifecycle_ceremony(
            crate::ui::viz::lifecycle_viz::CeremonyKind::LoopEscalate,
            self.loop_task_text(),
        );
    }

    /// Retire command ownership until terminal send/disconnect. Repeated
    /// stop/finish/detach keep the exact receiver; local decisions own no worker.
    pub(crate) fn loop_retire_pending(&mut self) {
        self.loop_cancel_experiment();
        self.loop_pending = match self.loop_pending.take() {
            Some(LoopPending::Baseline(rx, _)) => Some(LoopPending::RetiredBaseline(rx)),
            Some(LoopPending::Verify(rx)) => Some(LoopPending::RetiredVerify(rx)),
            retired @ Some(LoopPending::RetiredBaseline(_) | LoopPending::RetiredVerify(_)) => {
                retired
            }
            Some(LoopPending::Approval(_) | LoopPending::SelfIntegrate(_)) => {
                if let Some(approval) = self.pending_approval.take() {
                    let _ = approval.reply.send(Decision::Deny);
                }
                None
            }
            None => None,
        };
    }

    /// Retire an in-flight loop iteration while retaining its worker ownership.
    /// The existing advance drain path suppresses late output and releases the
    /// shared provider/tool slot only after terminal send or disconnect.
    fn loop_cancel_inflight(&mut self) {
        self.tools.rl().end_loop();
        self.loop_account_rl();
        if let Some(t) = self.thinking.as_mut() {
            t.begin_draining();
        }
        // Old steers die with their run. Give later operator input a fresh queue:
        // the retiring worker may already be past its cancellation check and
        // must never consume a post-stop follow-up at its next steer drain.
        let old_steers = std::mem::take(&mut self.steer_queue);
        let _ = old_steers.drain();
        self.clear_partial();
        self.loop_ctl.awaiting_turn = false;
        self.loop_ctl.cycle_started_ms = None;
        self.loop_ctl.pending_acceptance = None;
        self.loop_retire_pending();
        self.pending_approval = None;
    }

    /// Detach project-scoped autonomous state before `/cd` crosses a repository
    /// boundary. A live run is persisted as paused under its original project;
    /// nothing from it remains armed in the new project.
    pub(crate) fn loop_detach_for_workspace_change(&mut self) -> bool {
        let had_live_loop = self.loop_ctl.status != LoopStatus::Idle;
        self.loop_cancel_inflight();
        if matches!(
            self.loop_ctl.status,
            LoopStatus::Baselining
                | LoopStatus::Running
                | LoopStatus::Verifying
                | LoopStatus::AwaitingApproval
        ) {
            self.loop_ctl.status = LoopStatus::Paused;
            self.loop_ctl.wake_at = None;
            self.loop_ctl.cycle_started_ms = None;
            save(&self.loop_ctl);
        }
        self.loop_ctl = LoopState::default();
        self.loop_retire_pending();
        self.loop_dialog = None;
        self.loop_dialog_hits.clear();
        had_live_loop
    }

    /// The club that drives the current iteration, by escalation tier:
    /// - `Local` → a reachable local fleet club (in-hand when it is already
    ///   local; otherwise the smartest available non-SOTA seat),
    /// - `Swarm` → that club wrapped in [`SwarmClub`] (local Mixture-of-Agents),
    /// - `Sota`  → the SOTA club if reachable, else the local/in-hand club.
    ///
    /// Deli mode wraps whatever the tier selected in [`DeliClub`], so each
    /// iteration is itself a deep-think-over-time loop.
    fn loop_club(&self) -> Arc<dyn Club> {
        let local = self
            .loop_local_club()
            .unwrap_or_else(|| self.apply_loop_launch_route(self.bag.in_hand_with_fallback()));
        let base = match self.loop_ctl.tier {
            EscalationTier::Local => local,
            EscalationTier::Swarm => Arc::new(SwarmClub::from_env("swarm", local)),
            EscalationTier::Sota => self.loop_sota_club().unwrap_or(local),
        };
        let snap = crate::drive::deli::LoopRunwaySnapshot {
            started_ms: self.loop_ctl.started_ms,
            deadline_secs: self.loop_ctl.deadline_secs,
            token_budget: self.loop_ctl.token_budget,
            tokens_spent: self.loop_ctl.tokens_spent,
            max_iters: self.loop_ctl.max_iters,
            iteration: self.loop_ctl.iteration,
        };
        crate::drive::deli::set_active_loop_runway(Some(snap));
        if self.loop_ctl.deli && crate::drive::deli::check_deli_runway(None).is_ok() {
            Arc::new(DeliClub::from_env("deli", base))
        } else {
            base
        }
    }

    fn loop_local_club(&self) -> Option<Arc<dyn Club>> {
        let selected = select_loop_local_club(&self.bag)?;
        Some(self.apply_loop_launch_route(selected))
    }

    fn loop_sota_club(&self) -> Option<Arc<dyn Club>> {
        let selected = select_loop_sota_club(&self.bag)?;
        Some(self.apply_loop_launch_route(selected))
    }

    /// Preserve CLI launch-bound route/effort (`--driver`/`--model`/`--effort`)
    /// whenever loop club selection resolves to the currently active in-hand slot.
    fn apply_loop_launch_route(&self, selected: Arc<dyn Club>) -> Arc<dyn Club> {
        if let Some(bound) = &self.launch_route
            && bound.indices == self.bag.selected_route_indices()
            && bound.route == self.bag.in_hand_route_identity()
            && Arc::ptr_eq(&selected, &self.bag.in_hand())
        {
            return Arc::clone(&bound.club);
        }
        selected
    }

    fn loop_sota_available(&self) -> bool {
        self.loop_sota_club().is_some()
    }

    fn loop_status_text(&self) -> String {
        let st = &self.loop_ctl;
        if st.status == LoopStatus::Idle {
            return "loop: idle — /loop <task> (or set a /goal and /loop) to start".to_string();
        }
        let status = match st.status {
            LoopStatus::Idle => "idle",
            LoopStatus::Baselining => "baselining",
            LoopStatus::Running => "running",
            LoopStatus::Verifying => "verifying",
            LoopStatus::AwaitingApproval => "awaiting SOTA approval",
            LoopStatus::Paused => "paused",
            LoopStatus::Done => "done",
            LoopStatus::Stopped => "stopped",
            LoopStatus::Failed => "failed",
        };
        let what = if st.task.trim().is_empty() {
            self.goal
                .as_ref()
                .map(|g| g.text.trim().to_string())
                .unwrap_or_else(|| "(goal)".to_string())
        } else {
            st.task.clone()
        };
        let iters = if st.max_iters > 0 {
            format!("{}/{}", st.iteration, st.max_iters)
        } else {
            st.iteration.to_string()
        };
        let tier_name = match st.tier {
            EscalationTier::Local => "local",
            EscalationTier::Swarm => "swarm",
            EscalationTier::Sota => "SOTA",
        };
        let tier = if st.deli {
            format!("{tier_name} · deli")
        } else if st.podrace {
            format!("{tier_name} · podrace")
        } else {
            tier_name.to_string()
        };
        let tok_budget = if st.token_budget > 0 {
            st.token_budget.to_string()
        } else {
            "∞".to_string()
        };
        let deadline = if st.deadline_secs > 0 {
            st.deadline_secs.to_string()
        } else {
            "∞".to_string()
        };
        let cycle_line = match cycle_elapsed_secs(st) {
            Some(elapsed) => format!("\n  cycle   {elapsed}s"),
            None if st.status == LoopStatus::Running && st.wake_at.is_some() => {
                "\n  cycle   waiting".to_string()
            }
            None => String::new(),
        };
        let mut out = format!(
            "loop [{status}] → {what}\n  iter     {iters}\n  findings {} verified · {} hypotheses\n  \
             tools    {} calls · {} errors\n  stall    {}/{}\n  tier     {tier}\n  \
             tokens   ~{}/{tok_budget}\n  deadline {deadline}s{cycle_line}",
            st.findings.len(),
            st.hypotheses.len(),
            st.tool_calls_total,
            st.tool_errors_total,
            st.stale_count,
            st.stall_stop,
            st.tokens_spent,
        );
        if st.stall_pivots > 0
            || st.hold_streak > 0
            || st.tunnel_streak > 0
            || st.ledger_only_streak > 0
        {
            let mut flags = Vec::new();
            if st.stall_pivots > 0 {
                flags.push(format!(
                    "stall_pivots {}/{}",
                    st.stall_pivots,
                    if st.max_stall_pivots > 0 {
                        st.max_stall_pivots.to_string()
                    } else {
                        "∞".to_string()
                    }
                ));
            }
            if st.hold_streak > 0 {
                flags.push(format!(
                    "hold {}/{}",
                    st.hold_streak,
                    if st.max_hold_streak > 0 {
                        st.max_hold_streak.to_string()
                    } else {
                        "∞".to_string()
                    }
                ));
            }
            if st.tunnel_streak > 0 {
                flags.push(format!(
                    "tunnel {}/{}",
                    st.tunnel_streak,
                    if st.max_tunnel_streak > 0 {
                        st.max_tunnel_streak.to_string()
                    } else {
                        "∞".to_string()
                    }
                ));
            }
            if st.ledger_only_streak > 0 {
                flags.push(format!("ledger_only {}", st.ledger_only_streak));
            }
            out.push_str(&format!("\n  guards   {}", flags.join(" · ")));
        }
        if !st.steer_notes.is_empty() {
            out.push_str(&format!(
                "\n  steers   {} (ride every iteration)",
                st.steer_notes.len()
            ));
        }
        if st.self_edit {
            out.push_str(&format!(
                "\n  self     branch {} · worktree {}",
                st.self_branch.as_deref().unwrap_or("?"),
                st.workspace
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            ));
        }
        if let Some(e) = &st.last_error {
            out.push_str(&format!("\n  last err {e}"));
        }
        if let Some(red) = &st.last_failed_acceptance {
            out.push_str(&format!(
                "\n  gate     red · {} attempt(s) on unchanged state",
                red.attempts
            ));
        }
        if let Some(last) = st.escalations.last() {
            out.push_str(&format!(
                "\n  escalated {}× · last {} (iterations {}–{})",
                st.escalations.len(),
                last["kind"].as_str().unwrap_or("?"),
                last["iteration_start"],
                last["iteration_end"],
            ));
        }
        if let Some(experiment) = st.experiments.last() {
            out.push_str(&format!(
                "\n  deep     {} · {}\n  artifacts {}\n  reserved ~{} tokens (included above)",
                experiment.status,
                experiment.hypothesis,
                experiment.artifact_dir.display(),
                experiment.reserved_tokens,
            ));
        }
        out
    }

    /// Push a system notice into the transcript. (A sibling module can't call
    /// app_control's private `system_msg`, so the loop has its own; the `/self`
    /// teardown shares it.)
    pub(crate) fn note(&mut self, text: impl Into<Arc<str>>) {
        self.messages.push(Message::new(Role::System, text));
    }
}

pub(crate) fn cycle_elapsed_secs(st: &LoopState) -> Option<u64> {
    st.cycle_started_ms
        .map(|started| now_ms().saturating_sub(started) / 1000)
}

fn point_in_rect(x: u16, y: u16, rect: Rect) -> bool {
    x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}

// ---------------------------------------------------------------------------
// Pure state-machine helpers live in `loop_ctl/evidence.rs` (module-breakup
// step 3: evidence admission, reply folding, and budget/stall policy).
// ---------------------------------------------------------------------------

/// Fold one iteration's reply into the state: parse, dedup, update stall / dirs /
/// log / token estimate. Returns the count of fresh findings.
/// The workspace-and-tool-aware evidence check. Strictly stronger than the shared
/// [`has_evidence_tag`](crate::drive::iterate::has_evidence_tag): on top of requiring a
/// well-formed, non-placeholder citation, it resolves file-like sources against
/// the working tree and gates URL/command citations on a tool call that actually
/// succeeded. A text-only driver can't do either, which is why the weaker form
/// exists separately rather than this one being relaxed.
/// `HEAD` of a workspace, `None` outside a git repo. Captured at loop start
/// as the anchor for the per-iteration files-changed diff.
pub(crate) fn git_head(ws: Option<&Path>) -> Option<String> {
    let root = ws.unwrap_or_else(|| Path::new("."));
    if let Some(head) =
        crate::platform::workspace_store::capture_repo_probe("git", &["rev-parse", "HEAD"], root, 5)
    {
        return Some(head);
    }
    let nested = crate::agent::harness::competition_repo_root(root)
        .filter(|repo| repo != root)
        .or_else(|| {
            let repos = crate::agent::harness::nested_git_repos(root);
            (repos.len() == 1).then(|| repos[0].1.clone())
        })?;
    crate::platform::workspace_store::capture_repo_probe("git", &["rev-parse", "HEAD"], &nested, 5)
}

/// Whether loop escalation may offer a SOTA-tier seat at all (`ANGEL_LOOP_SOTA`, default on).
fn loop_sota_enabled() -> bool {
    crate::agent::harness::env_flag("ANGEL_LOOP_SOTA", true)
}

/// Whether OpenAI/Codex family seats may be chosen as the loop SOTA club.
/// All configured families are eligible by default. The operator can opt out.
fn loop_sota_allow_openai() -> bool {
    crate::agent::harness::env_flag("ANGEL_LOOP_SOTA_ALLOW_OPENAI", true)
}

/// ChatGPT-OAuth / Codex / GPT product seats (not API-billing classification).
pub(crate) fn is_openai_family_label(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    l.contains("openai")
        || l.contains("daybreak")
        || l.contains("codex")
        || l.contains("chatgpt")
        || l.starts_with("gpt-")
        || l == "gpt"
}

/// Whether a club label is eligible for the loop's Local tier.
/// Practice, swarm/MoA wrappers, and token-metered SOTA seats are out.
fn is_loop_local_label(label: &str) -> bool {
    let low = label.trim().to_ascii_lowercase();
    if low.is_empty() || crate::agent::club::is_logical_wrapper_label(&low) {
        return false;
    }
    !is_sota_label(label)
}

/// Pick the loop's initial-tier club, preserving the operator's selected model.
///
/// Order:
/// 1. `ANGEL_LOOP_LOCAL_CLUB` exact pin (when present and available)
/// 2. In-hand concrete club, including an explicitly selected OAuth model
/// 3. Smartest available non-SOTA, non-practice seat
fn select_loop_local_club(bag: &crate::agent::club::Bag) -> Option<Arc<dyn Club>> {
    let roster = bag.roster();
    let labels: Vec<String> = roster.iter().map(|c| c.label().to_string()).collect();
    let available: Vec<bool> = roster.iter().map(|c| bag.available_cached(c)).collect();
    let in_hand_raw = bag.in_hand();
    let in_hand_club = bag.in_hand_with_fallback();
    let in_hand = in_hand_raw.label().to_string();
    let pin = std::env::var("ANGEL_LOOP_LOCAL_CLUB")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let chosen = preferred_loop_local_label(&in_hand, &labels, &available, pin.as_deref())?;
    if chosen.eq_ignore_ascii_case(&in_hand) && bag.available_cached(&in_hand_raw) {
        return Some(in_hand_club);
    }
    roster
        .into_iter()
        .find(|c| c.label().eq_ignore_ascii_case(&chosen) && bag.available_cached(c))
}

/// Pure ranking used by [`select_loop_local_club`].
fn preferred_loop_local_label(
    in_hand: &str,
    labels: &[String],
    available: &[bool],
    pin: Option<&str>,
) -> Option<String> {
    debug_assert_eq!(labels.len(), available.len());
    if let Some(pin) = pin
        && let Some((i, label)) = labels
            .iter()
            .enumerate()
            .find(|(_, l)| l.eq_ignore_ascii_case(pin))
        && available.get(i).copied().unwrap_or(false)
    {
        return Some(label.clone());
    }
    if !in_hand.trim().is_empty()
        && !crate::agent::club::is_logical_wrapper_label(in_hand)
        && labels
            .iter()
            .zip(available.iter())
            .any(|(l, a)| l == in_hand && *a)
    {
        return Some(in_hand.to_string());
    }
    labels
        .iter()
        .zip(available.iter())
        .filter(|(_, a)| **a)
        .map(|(l, _)| l.clone())
        .filter(|l| is_loop_local_label(l))
        .max_by_key(|l| model_smartness(l, None, false))
}

/// Pick the loop's SOTA-tier club, preserving the selected model when available.
///
/// Order:
/// 1. `ANGEL_LOOP_SOTA_CLUB` exact pin (when present and available)
/// 2. In-hand club when it is already SOTA-class and allowed
/// 3. Other available SOTA-class seats, honoring any explicit
///    `ANGEL_LOOP_SOTA_ALLOW_OPENAI=0` restriction.
fn select_loop_sota_club(bag: &crate::agent::club::Bag) -> Option<Arc<dyn Club>> {
    if !loop_sota_enabled() {
        return None;
    }
    let allow_openai = loop_sota_allow_openai();
    let roster = bag.roster();
    let labels: Vec<String> = roster.iter().map(|c| c.label().to_string()).collect();
    let available: Vec<bool> = roster.iter().map(|c| bag.available_cached(c)).collect();
    let in_hand_raw = bag.in_hand();
    let in_hand_club = bag.in_hand_with_fallback();
    let in_hand = in_hand_raw.label().to_string();
    let pin = std::env::var("ANGEL_LOOP_SOTA_CLUB")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let chosen =
        preferred_loop_sota_label(&in_hand, &labels, &available, allow_openai, pin.as_deref())?;
    if chosen.eq_ignore_ascii_case(&in_hand) && bag.available_cached(&in_hand_raw) {
        return Some(in_hand_club);
    }
    roster
        .into_iter()
        .find(|c| c.label().eq_ignore_ascii_case(&chosen) && bag.available_cached(c))
}

/// Pure ranking used by [`select_loop_sota_club`] (testable without a live bag).
fn preferred_loop_sota_label(
    in_hand: &str,
    labels: &[String],
    available: &[bool],
    allow_openai: bool,
    pin: Option<&str>,
) -> Option<String> {
    debug_assert_eq!(labels.len(), available.len());
    if let Some(pin) = pin
        && let Some((i, label)) = labels
            .iter()
            .enumerate()
            .find(|(_, l)| l.eq_ignore_ascii_case(pin))
        && available.get(i).copied().unwrap_or(false)
    {
        return Some(label.clone());
    }

    let hand = in_hand.to_ascii_lowercase();
    let hand_stem = hand
        .split(['-', '·', ' ', '_'])
        .next()
        .unwrap_or("")
        .to_string();

    if is_sota_label(in_hand)
        && !crate::agent::club::is_logical_wrapper_label(in_hand)
        && labels
            .iter()
            .zip(available.iter())
            .any(|(l, a)| l == in_hand && *a)
        && (allow_openai || !is_openai_family_label(in_hand))
    {
        return Some(in_hand.to_string());
    }

    let mut ranked: Vec<(u8, String)> = labels
        .iter()
        .zip(available.iter())
        .filter(|(_, a)| **a)
        .map(|(l, _)| l.clone())
        .filter(|l| is_sota_label(l) && !crate::agent::club::is_logical_wrapper_label(l))
        .filter(|l| allow_openai || !is_openai_family_label(l))
        .map(|l| {
            let low = l.to_ascii_lowercase();
            let affinity = if !hand_stem.is_empty()
                && (low.contains(&hand_stem)
                    || hand.contains(low.split(['-', '·', ' ', '_']).next().unwrap_or("")))
            {
                0u8
            } else {
                1
            };
            (affinity, l)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, l)| l).next()
}

/// Run the goal's acceptance command and judge it. Ground truth for done-detection
/// — far stronger than the model's "I'm done". When the command emits a libtest
/// summary, it is scored through the LEVI / `reinforce` test reward (with a
/// zero-test guard) rather than the bare exit code; otherwise it falls back to
/// exit status. Lint is not inferred from absent diagnostics in test-only
/// output. Only as strong as the configured command itself.
fn run_accept_cmd(
    cmd: &str,
    baseline_passed: Option<usize>,
    workspace: &Path,
    subject: &str,
) -> VerifyResult {
    let evidence = match EvaluatorEvidence::run_shell(
        "loop acceptance verifier",
        cmd,
        workspace,
        crate::drive::reinforce::TEST_VERIFIER_CONTRACT,
        subject,
    ) {
        Ok(evidence) => evidence,
        Err(e) => {
            return VerifyResult {
                passed: false,
                summary: format!("could not run `{cmd}`: {e}"),
                detail: String::new(),
                receipt: None,
            };
        }
    };
    let combined = evidence.output();
    // Both structured rewards and ordinary exit-only checks require a
    // trustworthy, complete receipt. A threshold cannot override that gate.
    if let Err(error) = evidence.validate_for_scoring() {
        return VerifyResult {
            passed: false,
            summary: format!("REJECTED EVIDENCE: {error}"),
            detail: failure_detail(combined),
            receipt: Some(VerifyReceipt::of(&evidence)),
        };
    }

    // LEVI / RLVR verifiable reward: when there's a test summary, score it densely.
    if combined.contains("test result:") {
        let t = crate::agent::harness::parse_test_result(combined);
        let reward_result = TestReward.score(RewardInput::EvaluatorEvidence(&evidence));
        let (reward, evidence_note, reward_valid) = match reward_result {
            Ok(reward) => (reward, String::new(), true),
            Err(error) => (0.0, format!(" · REJECTED EVIDENCE: {error}"), false),
        };
        // Reward-hack guards: a "green" with zero executed tests is not a pass, and
        // a green whose pass-count fell below the pre-edit baseline is a regression
        // (tests deleted / disabled to fake a pass) — reject it.
        let regressed = baseline_passed.is_some_and(|b| t.passed < b);
        let passed = reward_valid && t.passed > 0 && reward >= verify_threshold() && !regressed;
        let note = if regressed {
            format!(
                " · REJECTED: {} passed < baseline {}",
                t.passed,
                baseline_passed.unwrap_or(0)
            )
        } else {
            String::new()
        };
        return VerifyResult {
            passed,
            summary: format!(
                "RLVR reward {reward:.2} · {} passed / {} failed{note}{evidence_note}",
                t.passed, t.failed
            ),
            detail: if passed {
                String::new()
            } else {
                failure_detail(combined)
            },
            receipt: Some(VerifyReceipt::of(&evidence)),
        };
    }

    // No verifiable signal → exit status.
    let passed = evidence.succeeded();
    let summary = if passed {
        format!("`{cmd}` exit 0")
    } else {
        let code = evidence
            .exit_code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_string());
        let tail = combined
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        format!("`{cmd}` exit {code}: {tail}")
    };
    let detail = if passed {
        String::new()
    } else {
        failure_detail(combined)
    };
    VerifyResult {
        passed,
        summary,
        detail,
        receipt: Some(VerifyReceipt::of(&evidence)),
    }
}

/// The actionable slice of a failed check's output — failing test names,
/// panics, assertions, compiler errors — bounded so it can ride the next
/// iteration's prompt without flooding it. "3 passed / 2 failed" tells the
/// next iteration nothing it can act on; WHICH tests failed and WHY does.
/// Falls back to the output tail when nothing matches (a script that just
/// prints and exits nonzero). Shared with the `/self` Layer-2 gate.
pub(crate) fn failure_detail(combined: &str) -> String {
    const MAX_LINES: usize = 12;
    const MAX_LINE_CHARS: usize = 240;
    let mut seen = HashSet::new();
    let mut picked: Vec<&str> = combined
        .lines()
        .map(str::trim)
        .filter(|l| {
            if l.is_empty() {
                return false;
            }
            let ll = l.to_ascii_lowercase();
            l.contains("FAILED")
                || ll.contains("panicked at")
                || ll.contains("assert")
                || ll.starts_with("error")
        })
        .filter(|l| seen.insert(*l))
        .take(MAX_LINES)
        .collect();
    if picked.is_empty() {
        picked = combined
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .rev()
            .take(MAX_LINES / 2)
            .collect();
        picked.reverse();
    }
    picked
        .into_iter()
        .map(|l| {
            if l.chars().count() > MAX_LINE_CHARS {
                l.chars().take(MAX_LINE_CHARS).collect()
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reward threshold a verifiable check must meet to count as done. `ANGEL_LOOP_VERIFY_THRESHOLD` (default 1.0 = all green).
fn verify_threshold() -> f32 {
    std::env::var("ANGEL_LOOP_VERIFY_THRESHOLD")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1.0)
}

/// Run a command in `dir` and return its passing-test count (the pre-edit
/// baseline for the regression guard). 0 if the command can't run or emits no
/// complete test summary. An incomplete capture cannot pin a pre-edit count.
pub(crate) fn count_passed_in(cmd: &str, dir: &Path) -> usize {
    let Ok(command) = crate::agent::harness::exec::sandboxed_workspace_sh(cmd, dir, dir) else {
        return 0;
    };
    let Ok(capture) = crate::agent::harness::output_timed_captured(
        command,
        crate::agent::harness::tool_timeout(),
    ) else {
        return 0;
    };
    count_passed_from_capture(&capture)
}

fn count_passed_from_capture(capture: &crate::agent::harness::exec::TimedCapture) -> usize {
    if capture.timed_out || capture.cancelled || !capture.output_complete() {
        return 0;
    }
    let mut combined = String::from_utf8_lossy(&capture.output.stdout).into_owned();
    combined.push('\n');
    combined.push_str(&String::from_utf8_lossy(&capture.output.stderr));
    crate::agent::harness::parse_test_result(&combined).passed
}

/// Tolerant detection of the model's done sentinel: any line that — stripped of
/// surrounding markdown/punctuation — is `LOOP_DONE` (or `LOOPDONE`). Catches
/// `**LOOP_DONE**`, `LOOP_DONE.`, `- LOOP_DONE`, etc., without matching prose that
/// merely mentions it mid-sentence.
/// Split the leading whitespace-delimited word from the rest of the string.
pub(crate) fn split_word(s: &str) -> (&str, &str) {
    match s.trim().split_once(char::is_whitespace) {
        Some((w, rest)) => (w, rest.trim()),
        None => (s.trim(), ""),
    }
}

/// Split `"<interval> <task…>"`: if the first token parses as an interval, return
/// `(secs, task)`; otherwise the whole string is the task at interval 0.
pub(crate) fn split_interval(s: &str) -> (u64, String) {
    let s = s.trim();
    match s.split_once(char::is_whitespace) {
        Some((first, rest)) => match parse_interval(first) {
            Some(iv) => (iv, rest.trim().to_string()),
            None => (0, s.to_string()),
        },
        None => match parse_interval(s) {
            Some(iv) => (iv, String::new()),
            None => (0, s.to_string()),
        },
    }
}

pub(crate) fn parse_loop_start_options(task: &str) -> (String, Option<usize>) {
    let mut rest = task.trim();
    let mut max_iters = None;
    while let Some((first, tail)) = next_word(rest) {
        let token = first.trim().trim_start_matches('[').trim_end_matches(']');
        let lower = token.to_ascii_lowercase();
        let parsed = if is_endless_word(&lower) {
            Some(0)
        } else {
            lower
                .split_once('=')
                .and_then(|(key, value)| {
                    matches!(key, "iterations" | "iters" | "max" | "max_iters").then_some(value)
                })
                .and_then(|value| {
                    if is_endless_word(value) {
                        Some(0)
                    } else {
                        value.parse::<usize>().ok()
                    }
                })
        };
        let Some(value) = parsed else {
            break;
        };
        max_iters = Some(value);
        rest = tail.trim_start();
    }
    (rest.to_string(), max_iters)
}

pub(crate) fn parse_usize_or_endless(raw: &str) -> Option<usize> {
    let value = raw.trim().to_ascii_lowercase();
    if is_endless_word(&value) {
        Some(0)
    } else {
        value.parse::<usize>().ok()
    }
}

fn is_endless_word(value: &str) -> bool {
    matches!(
        value,
        "0" | "∞" | "endless" | "forever" | "infinite" | "infinity" | "no_limit" | "unlimited"
    )
}

fn next_word(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    match s.find(char::is_whitespace) {
        Some(idx) => Some((&s[..idx], &s[idx..])),
        None => Some((s, "")),
    }
}

/// Parse `30s` / `5m` / `2h` / bare seconds into seconds.
pub(crate) fn parse_interval_secs(tok: &str) -> Option<u64> {
    parse_interval(tok)
}

/// Parse `30s` / `5m` / `2h` / bare seconds into seconds.
fn parse_interval(tok: &str) -> Option<u64> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    let (num, mult) = if let Some(n) = t.strip_suffix('s') {
        (n, 1)
    } else if let Some(n) = t.strip_suffix('m') {
        (n, 60)
    } else if let Some(n) = t.strip_suffix('h') {
        (n, 3600)
    } else {
        (t, 1)
    };
    // Clamp the interval to a sane maximum (~100 years). An unbounded value both
    // overflows the `n * mult` multiply (panic in debug / wrap in release) and,
    // downstream, panics `Instant::now() + Duration::from_secs(n)` (the Add impl
    // `expect`s on overflow), which would tear down the TUI from a single typed
    // `/loop 99999999999999999999s` command. `saturating_mul` + `.min` keeps the
    // clock arithmetic safe.
    num.trim()
        .parse::<u64>()
        .ok()
        .map(|n| n.saturating_mul(mult).min(MAX_LOOP_INTERVAL_SECS))
}

/// Upper bound on a loop wake interval (~100 years). Far above any real cadence,
/// and comfortably within the range where `Instant + Duration` cannot overflow.
/// An iteration with this many tool calls or fewer, and nothing to show for
/// them, counts as idle (see `LoopState::idle_wait`). From the bitcoin loop
/// of 2026-09-24: its status-only iterations made 0-12 calls, its working
/// ones 168-207.
const LOOP_IDLE_CALLS: usize = 12;
/// How long the loop waits after an idle iteration, unless woken earlier.
const LOOP_IDLE_WAIT_SECS: u64 = 300;
const MAX_LOOP_INTERVAL_SECS: u64 = 100 * 365 * 24 * 3600;
/// Liveness refresh for `updated_ms` while an iteration is in flight.
const LOOP_HEARTBEAT_MS: u64 = 60_000;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/loop_ctl__interval_stress.rs"]
mod interval_stress;

// ---------------------------------------------------------------------------
// Persistence (mirror session.rs: atomic temp + rename; crash-safe)
// ---------------------------------------------------------------------------

#[cfg(test)]
fn store_path() -> PathBuf {
    explicit_loop_file().unwrap_or_else(|| angel_dir().join("loop.json"))
}

#[cfg(test)]
fn store_path_for(workspace: Option<&Path>) -> PathBuf {
    store_path_for_session(workspace, None)
}

fn store_path_for_session(workspace: Option<&Path>, session_id: Option<&str>) -> PathBuf {
    if let Some(path) = explicit_loop_file() {
        return path;
    }
    match workspace {
        Some(workspace) => {
            let identity = crate::platform::workspace_store::repo_identity(workspace);
            if let Some(session_id) = session_id.filter(|id| !id.trim().is_empty()) {
                let session_key = crate::knowledge::cut::sha256_hex(session_id.as_bytes());
                angel_subdir("loops").join(format!("{}--{session_key}.json", identity.key))
            } else {
                workspace_json_path_in(&angel_subdir("loops"), &identity.root)
            }
        }
        None => angel_dir().join("loop.json"),
    }
}

fn explicit_loop_file() -> Option<PathBuf> {
    std::env::var("ANGEL_LOOP_FILE")
        .ok()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

/// Settlement credits are a projection of the canonical restart checkpoint,
/// never the in-memory log or the optional watchdog JSONL cursor.
#[derive(Clone, Debug)]
pub(crate) struct DurableLoopEvents {
    pub(crate) loop_id: String,
    pub(crate) workspace: PathBuf,
    pub(crate) rows: Vec<(usize, bool)>,
    pub(crate) plans: BTreeMap<usize, crate::drive::together_settlement::planning::Input>,
}

impl LoopState {
    /// Called only by the two harvest paths after they append a new log row.
    /// Save, heartbeat and load deliberately never derive research provenance.
    pub(crate) fn snapshot_settlement_plan(&mut self) {
        let iterations: BTreeSet<_> = self.log.iter().map(|row| row.iteration).collect();
        let mut kept = 0;
        self.settlement_plans.retain(|iteration, input| {
            let keep =
                *iteration > 0 && iterations.contains(iteration) && input.valid() && kept < 4096;
            kept += usize::from(keep);
            keep
        });
        if self.iteration == 0
            || self.log.len() > 4096
            || self.settlement_plans.len() >= 4096
            || self.settlement_plans.contains_key(&self.iteration)
            || self
                .log
                .last()
                .is_none_or(|row| row.iteration != self.iteration)
        {
            return;
        }
        let Some(workspace) = self.workspace.as_deref() else {
            return;
        };
        match crate::drive::together_settlement::planning::input(workspace, &self.task) {
            Ok(Some(input)) => {
                self.settlement_plans.insert(self.iteration, input);
            }
            Ok(None) => {}
            Err(error) => eprintln!("[labyrinth] settlement planning unavailable: {error}"),
        }
    }

    fn confirm_settlement_checkpoint(&self) {
        let iterations: BTreeSet<_> = self.log.iter().map(|row| row.iteration).collect();
        let events = self
            .workspace
            .as_ref()
            .filter(|_| !self.id.is_empty() && self.id.len() <= 256 && self.log.len() <= 4096)
            .map(|workspace| DurableLoopEvents {
                loop_id: self.id.clone(),
                workspace: workspace.clone(),
                rows: self
                    .log
                    .iter()
                    .map(|r| (r.iteration, r.workspace_changed))
                    .collect(),
                plans: self
                    .settlement_plans
                    .iter()
                    .filter(|(iteration, input)| {
                        **iteration > 0 && iterations.contains(*iteration) && input.valid()
                    })
                    .take(self.log.len().min(4096))
                    .map(|(&iteration, input)| (iteration, input.clone()))
                    .collect(),
            });
        *self.settlement_checkpoint.borrow_mut() = events;
    }

    pub(crate) fn durable_settlement_events(&self) -> Option<DurableLoopEvents> {
        self.settlement_checkpoint
            .borrow()
            .as_ref()
            .filter(|events| {
                events.loop_id == self.id && self.workspace.as_ref() == Some(&events.workspace)
            })
            .cloned()
    }

    #[cfg(test)]
    pub(crate) fn confirm_settlement_checkpoint_for_test(&self) {
        self.confirm_settlement_checkpoint();
    }
}

/// Persist the loop atomically. Idle/unscoped loops publish no checkpoint;
/// failed writes return the publication error without advancing confirmation.
fn save_checkpoint(st: &LoopState) -> Result<Option<String>, String> {
    if st.status == LoopStatus::Idle {
        return Ok(None);
    }
    let path = store_path_for_session(st.workspace.as_deref(), st.owner_session_id.as_deref());
    let Some(workspace) = st.workspace.as_deref() else {
        return Ok(None);
    };
    let mut set_aside = None;
    if path.exists() {
        match load_from_path(path.clone()) {
            Ok(existing) => {
                let matches = existing.workspace.as_deref().is_some_and(|root| {
                    let stored = crate::platform::workspace_store::repo_identity(root);
                    crate::platform::workspace_store::matches_project(
                        workspace,
                        &stored.root,
                        &stored.key,
                    )
                });
                if !matches {
                    return Err(format!(
                        "existing checkpoint {} does not belong to this project",
                        path.display()
                    ));
                }
            }
            Err(error) if is_missing_checkpoint(&error) => {}
            Err(error) if set_aside_destination(&error).is_some() => set_aside = Some(error),
            Err(error) => return Err(error),
        }
    }
    let json = serde_json::to_string_pretty(st)
        .map_err(|error| format!("serialize loop checkpoint {}: {error}", path.display()))?;
    crate::platform::workspace_store::write_private_atomic(&path, json.as_bytes())
        .map_err(|error| format!("publish loop checkpoint {}: {error}", path.display()))?;
    // Read the actual committed (secret-redacted) restart checkpoint, not a
    // separately re-redacted in-memory serialization. Concurrent replacement
    // can only confirm rows present in that same loop/workspace checkpoint.
    if let Ok(recorded) = std::fs::read(&path)
        && let Ok(recorded) = serde_json::from_slice::<LoopState>(&recorded)
        && recorded.id == st.id
        && recorded.workspace == st.workspace
    {
        recorded.confirm_settlement_checkpoint();
        *st.settlement_checkpoint.borrow_mut() = recorded.settlement_checkpoint.into_inner();
    }
    // The canonical restart checkpoint owns publication. Never advance the
    // watchdog projection when that checkpoint did not commit.
    persist_state_dir(st);
    Ok(set_aside)
}

/// Preserve best-effort checkpointing for routine loop updates. Stop and pause
/// surface the same failure through their command result. A corrupt file is
/// renamed aside inside `save_checkpoint` so the publish is not wedged.
pub fn save(st: &LoopState) {
    let _ = save_checkpoint(st);
}

/// Best-effort mirror of the run's state to `ANGEL_LOOP_STATE_DIR/state/` (deli's
/// schema, extended) so an out-of-process watchdog can read progress + liveness.
/// A no-op when the dir is unset; IO failures are swallowed so it can't break a run.
fn persist_state_dir(st: &LoopState) {
    let Ok(base) = std::env::var("ANGEL_LOOP_STATE_DIR") else {
        return;
    };
    if base.trim().is_empty() {
        return;
    }
    let Some(workspace) = st.workspace.as_deref() else {
        return; // unscoped watchdog state could steer an unrelated project
    };
    let identity = crate::platform::workspace_store::repo_identity(workspace);
    let dir = std::path::Path::new(&base)
        .join(&identity.key)
        .join("state");
    let Ok(directory) = crate::platform::workspace_store::private_io::PrivateDirectory::open(&dir)
    else {
        return;
    };
    let status = serde_json::json!({
        "status": format!("{:?}", st.status).to_lowercase(),
        "tier": format!("{:?}", st.tier).to_lowercase(),
        "podrace": st.podrace,
        "iteration": st.iteration,
        "max_iters": st.max_iters,
        "total_findings": st.findings.len(),
        "total_hypotheses": st.hypotheses.len(),
        "stale_count": st.stale_count,
        "stall_pivots": st.stall_pivots,
        "hold_streak": st.hold_streak,
        "tunnel_streak": st.tunnel_streak,
        "ledger_only_streak": st.ledger_only_streak,
        "tool_calls_total": st.tool_calls_total,
        "tool_errors_total": st.tool_errors_total,
        "execution_blocker": st.execution_blocker,
        "escalations": st.escalations.len(),
        "last_escalation": st.escalations.last(),
        "outcome_actions_seen": st.outcome_actions_seen.len(),
        "workspace_fingerprint": st.last_workspace_fingerprint,
        "tokens_spent": st.tokens_spent,
        "token_budget": st.token_budget,
        "deadline_secs": st.deadline_secs,
        "run_elapsed_secs": now_ms().saturating_sub(st.started_ms) / 1000,
        "cycle_elapsed_secs": cycle_elapsed_secs(st),
        "heartbeat_ms": now_ms(),
        "pid": std::process::id(),
        "project_key": identity.key,
        "workspace": identity.root,
    });
    let _ = directory.replace(
        std::ffi::OsStr::new("progress.json"),
        status.to_string().as_bytes(),
    );
    let acceptance = serde_json::json!({
        "accept_cmd": st.accept_cmd,
        "baseline_passed": st.baseline_passed,
        "last_red": st.last_failed_acceptance.as_ref().map(|red| serde_json::json!({
            "attempts": red.attempts,
            "workspace_fingerprint": red.workspace_fingerprint,
            "summary": red.summary,
            "detail": red.detail,
        })),
    });
    let _ = directory.replace(
        std::ffi::OsStr::new("acceptance.json"),
        acceptance.to_string().as_bytes(),
    );
    sync_jsonl(
        &directory,
        std::ffi::OsStr::new("findings.jsonl"),
        &st.findings,
        &st.persisted_findings,
        |f| serde_json::json!({ "finding": f }).to_string(),
    );
    sync_jsonl(
        &directory,
        std::ffi::OsStr::new("iteration_log.jsonl"),
        &st.log,
        &st.persisted_log,
        |l| {
            serde_json::json!({
                "iteration": l.iteration,
                "direction": l.direction,
                "new_findings": l.new_findings,
                "reported_findings": l.reported_findings,
                "unverified_findings": l.unverified_findings,
                "tool_calls": l.tool_calls,
                "tool_errors": l.tool_errors,
                "duplicate_costly_actions": l.duplicate_costly_actions,
                "outcome_progress": l.outcome_progress,
                "novel_outcome_actions": l.novel_outcome_actions,
                "workspace_changed": l.workspace_changed,
                "evidence_review": l.evidence_review,
                "stale_count": l.stale_count,
                "ts_ms": l.ts_ms,
            })
            .to_string()
        },
    );
}

/// Mirror a push-only Vec as JSONL, appending only the rows not yet written
/// this process-lifetime — a full rewrite per save made an endless run's disk
/// cost O(n²). A zero counter (fresh start or resume) rewrites the file so a
/// prior run's stale mirror can't linger; a vanished file falls back to a
/// rewrite. Best-effort like the rest of the watchdog mirror: IO failures
/// leave the counter unchanged so the next save retries the same tail.
fn sync_jsonl<T>(
    directory: &crate::platform::workspace_store::private_io::PrivateDirectory,
    name: &std::ffi::OsStr,
    rows: &[T],
    written: &std::cell::Cell<usize>,
    mut render: impl FnMut(&T) -> String,
) {
    use std::io::Write;
    let mut done = written.get().min(rows.len());
    if done == rows.len() && done > 0 {
        return;
    }
    let Ok(previous) = directory.existing(name) else {
        return;
    };
    if done > 0 && previous.is_none() {
        done = 0;
    }
    let mut buf = String::new();
    for (i, row) in rows[done..].iter().enumerate() {
        if done + i > 0 {
            buf.push('\n');
        }
        buf.push_str(&render(row));
    }
    let result = if done == 0 {
        // Initial/resumed mirrors replace stale rows atomically; new files are
        // private before the first byte and no preexisting entry is truncated.
        directory.replace(name, buf.as_bytes())
    } else {
        directory
            .append(name)
            .and_then(|mut file| file.write_all(buf.as_bytes()))
    };
    if result.is_ok() {
        written.set(rows.len());
    }
}

/// Load a saved loop. Rebuilds runtime ledgers and clears in-flight flags.
/// Previously running/verifying campaigns re-arm under the existing budget
/// and task gates. Explicit pauses/stops and interrupted approvals stay parked.
#[cfg(test)]
pub fn load() -> Option<LoopState> {
    load_from_path(store_path()).ok()
}

#[cfg(test)]
pub fn load_for(workspace: &Path) -> Option<LoopState> {
    let expected = crate::platform::workspace_store::repo_identity(workspace);
    let state = load_from_path(store_path_for(Some(workspace))).ok()?;
    let stored_workspace = state.workspace.as_deref()?;
    let stored = crate::platform::workspace_store::repo_identity(stored_workspace);
    (stored.key == expected.key && stored.root == expected.root).then_some(state)
}

/// Load only the loop checkpoint owned by this cockpit session. Default storage
/// is keyed by both repository and session; `ANGEL_LOOP_FILE` remains an
/// explicit single-file override for tests and operator-directed recovery.
pub fn load_for_session(workspace: &Path, session_id: &str) -> Result<Option<LoopState>, String> {
    let expected = crate::platform::workspace_store::repo_identity(workspace);
    let explicit = explicit_loop_file().is_some();
    let state = match load_from_path(store_path_for_session(Some(workspace), Some(session_id))) {
        Ok(state) => state,
        Err(error) if is_missing_checkpoint(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some(stored_workspace) = state.workspace.as_deref() else {
        return Ok(None);
    };
    let stored = crate::platform::workspace_store::repo_identity(stored_workspace);
    if stored.key != expected.key || stored.root != expected.root {
        return Ok(None);
    }
    Ok((explicit || state.owner_session_id.as_deref() == Some(session_id)).then_some(state))
}

const MISSING_CHECKPOINT_PREFIX: &str = "missing loop checkpoint";
const SET_ASIDE_PREFIX: &str = "loop checkpoint was unreadable and set aside at ";

fn is_missing_checkpoint(error: &str) -> bool {
    error.starts_with(MISSING_CHECKPOINT_PREFIX)
}

fn set_aside_destination(error: &str) -> Option<&str> {
    let path = error.strip_prefix(SET_ASIDE_PREFIX)?.trim();
    (!path.is_empty()).then_some(path)
}

fn set_aside_notice(aside: &Path) -> String {
    format!("{SET_ASIDE_PREFIX}{}", aside.display())
}

/// Rename a corrupt checkpoint beside itself. The new name is
/// `<file>.corrupt-<unix_ms>`. Never deletes the bytes, and never replaces an
/// existing aside file.
fn set_corrupt_checkpoint_aside(path: &Path) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "loop.json".to_string());
    let stamp = now_ms();
    let mut aside = parent.join(format!("{name}.corrupt-{stamp}"));
    let mut extra = 1u32;
    while aside.exists() {
        aside = parent.join(format!("{name}.corrupt-{stamp}-{extra}"));
        extra = extra.saturating_add(1);
        if extra > 1000 {
            break;
        }
    }
    std::fs::rename(path, &aside).map_err(|error| {
        format!(
            "could not set aside corrupt loop checkpoint {}: {error}",
            path.display()
        )
    })?;
    Ok(aside)
}

/// A corrupt file is set aside and reported once. If the rename fails, the
/// original read/parse error stands and the bytes stay where they are.
fn read_corrupt_checkpoint(path: &Path, original: String) -> Result<LoopState, String> {
    Err(match set_corrupt_checkpoint_aside(path) {
        Ok(aside) => set_aside_notice(&aside),
        Err(_) => original,
    })
}

/// A saved loop that was just set aside is absent for the caller, with the
/// notice to report once. Any other read error still refuses.
fn carry_on_if_set_aside(
    loaded: Result<Option<LoopState>, String>,
) -> Result<(Option<LoopState>, Option<String>), String> {
    match loaded {
        Ok(saved) => Ok((saved, None)),
        Err(error) if set_aside_destination(&error).is_some() => Ok((None, Some(error))),
        Err(error) => Err(error),
    }
}

fn with_checkpoint_notice(mut message: String, set_aside: Option<String>) -> String {
    if let Some(error) = set_aside {
        message.push_str(&format!("\nsaved loop checkpoint unreadable: {error}"));
    }
    message
}

/// Read a loop checkpoint. A missing file is [`MISSING_CHECKPOINT_PREFIX`].
/// Truncated, malformed, or non-UTF-8 bytes are renamed aside and reported as
/// [`SET_ASIDE_PREFIX`]; a failed rename keeps the original error and the file.
fn load_from_path(path: PathBuf) -> Result<LoopState, String> {
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{MISSING_CHECKPOINT_PREFIX} {}", path.display()));
        }
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            return read_corrupt_checkpoint(
                &path,
                format!("read loop checkpoint {}: {error}", path.display()),
            );
        }
        Err(error) => {
            return Err(format!("read loop checkpoint {}: {error}", path.display()));
        }
    };
    let mut st: LoopState = match serde_json::from_str(&raw) {
        Ok(st) => st,
        Err(error) => {
            return read_corrupt_checkpoint(
                &path,
                format!(
                    "loop checkpoint {} is truncated or malformed JSON ({error}); refusing to treat it as absent",
                    path.display()
                ),
            );
        }
    };
    // Legacy snapshots cannot distinguish inherited defaults from operator choices.
    // Do not infer authority to stop a run from those ambiguous values.
    if !st.operator_caps {
        st.paused_for_cap |= st.status == LoopStatus::Paused && budget_tripped(&st).is_some();
        st.clear_caps();
    }
    sanitize_loaded_acceptance_memo(&mut st);
    st.seen = st
        .findings
        .iter()
        .map(|f| normalize(f))
        .filter(|k| !k.is_empty())
        .collect();
    st.seen_hypotheses = st
        .hypotheses
        .iter()
        .map(|f| normalize(finding_claim(f)))
        .filter(|k| !k.is_empty())
        .collect();
    st.wake_at = None;
    st.awaiting_turn = false;
    if st.status == LoopStatus::Baselining {
        // Old files did not persist whether a baseline was started while paused.
        // Recapture the predicate, then park unless active intent was recorded.
        st.baseline_resume_to.get_or_insert(LoopStatus::Paused);
        st.cycle_started_ms = None;
        let delayed = st.last_error.as_deref() == Some("baseline worker died");
        st.wake_at = Some(Instant::now() + Duration::from_secs(if delayed { 60 } else { 0 }));
    } else if matches!(st.status, LoopStatus::Running | LoopStatus::Verifying) {
        st.status = LoopStatus::Running;
        st.cycle_started_ms = None;
        // Restart does not erase a retained blocker or turn it into an
        // immediate paid retry. Task/goal and budget checks still run in arm.
        let blocked = st.retry_after_error
            || st.execution_blocker.is_some()
            || st
                .last_error
                .as_deref()
                .is_some_and(|error| error.starts_with("goal durability checkpoint failed ("))
            || st.last_error.as_deref() == Some("verify worker died")
            || st
                .last_error
                .as_deref()
                .is_some_and(crate::agent::club::error_requires_provider_action);
        let delay = if blocked {
            st.interval_secs.clamp(60, MAX_LOOP_INTERVAL_SECS)
        } else {
            0
        };
        st.wake_at = Some(
            Instant::now()
                .checked_add(Duration::from_secs(delay))
                .unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)),
        );
    } else if st.status == LoopStatus::AwaitingApproval {
        // A missing approval receiver is not consent to SOTA or integration.
        st.status = LoopStatus::Paused;
        st.cycle_started_ms = None;
    }
    st.confirm_settlement_checkpoint();
    Ok(st)
}

fn sanitize_loaded_acceptance_memo(st: &mut LoopState) {
    if st.last_failed_acceptance.is_none() {
        return;
    }
    let Some(command) = st.accept_cmd.as_deref() else {
        st.last_failed_acceptance = None;
        return;
    };
    let config_identity = acceptance_config_identity(st.baseline_passed);
    let workspace_fingerprint = st
        .workspace
        .as_deref()
        .and_then(acceptance_workspace_fingerprint);
    let valid = st.last_failed_acceptance.as_ref().is_some_and(|memo| {
        acceptance_memo_matches(
            memo,
            command,
            &config_identity,
            workspace_fingerprint.as_deref(),
        )
    });
    if !valid {
        st.last_failed_acceptance = None;
        return;
    }
    if let Some(memo) = st.last_failed_acceptance.as_mut() {
        memo.summary = clip_acceptance_receipt(&memo.summary, ACCEPTANCE_RED_MEMO_SUMMARY_CHARS);
        memo.detail = clip_acceptance_receipt(&memo.detail, ACCEPTANCE_RED_MEMO_DETAIL_CHARS);
        memo.attempts = memo.attempts.clamp(1, ACCEPTANCE_RED_MEMO_MAX_ATTEMPTS);
    }
}

fn clear_file_for(
    workspace: Option<&Path>,
    session_id: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(workspace) = workspace else {
        return Ok(None);
    };
    let path = store_path_for_session(Some(workspace), session_id);
    if !path.exists() {
        return Ok(None);
    }
    let state = match load_from_path(path.clone()) {
        Ok(state) => state,
        Err(error) if is_missing_checkpoint(&error) => return Ok(None),
        Err(error) if set_aside_destination(&error).is_some() => return Ok(Some(error)),
        Err(error) => return Err(error),
    };
    let owned = state.workspace.as_deref().is_some_and(|root| {
        let stored = crate::platform::workspace_store::repo_identity(root);
        crate::platform::workspace_store::matches_project(workspace, &stored.root, &stored.key)
    });
    if !owned {
        return Err(format!(
            "existing checkpoint {} does not belong to this project",
            path.display()
        ));
    }
    crate::platform::workspace_store::remove_durable(&path)
        .map_err(|error| format!("remove loop checkpoint {}: {error}", path.display()))?;
    Ok(None)
}

fn gen_id() -> String {
    format!("{:013}-{}", now_ms(), std::process::id())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/loop_ctl__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/autonomy_tests.rs"]
mod autonomy_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/baseline_recovery_tests.rs"]
mod baseline_recovery_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/retry_tests.rs"]
mod retry_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/retry_recovery_tests.rs"]
mod retry_recovery_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/cancel_tests.rs"]
mod cancel_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/private_io_tests.rs"]
mod private_io_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/baseline_capture_tests.rs"]
mod baseline_capture_tests;

fn infer_task_direction(task: &str) -> crate::drive::labyrinth::search_wheel::Direction {
    let lower = task.to_ascii_lowercase();
    if lower.contains("lower is better") || lower.contains("minimize") {
        return crate::drive::labyrinth::search_wheel::Direction::Lower;
    }
    if lower.contains("higher is better")
        || lower.contains("maximize")
        || lower.contains("composite")
        || lower.contains("throughput")
    {
        return crate::drive::labyrinth::search_wheel::Direction::Higher;
    }
    crate::drive::labyrinth::search_wheel::Direction::Lower
}

#[cfg(test)]
#[path = "../../../tests/cockpit/loop_ctl/settlement_planning_tests.rs"]
mod settlement_planning_tests;
