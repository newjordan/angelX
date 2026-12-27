//! Pure loop state-machine helpers: evidence admission, reply folding, and
//! budget/stall policy (module-breakup step 3, extracted from `loop_ctl.rs`).
//!
//! Everything here is unit-testable without threads or an `App`: fold one
//! iteration's reply into [`LoopState`], decide which evidence citations are
//! admissible, register costly/outcome actions, and evaluate the budgets that
//! pause a loop. The parent re-exports the functions its `App` methods call.

use crate::agent::harness::book::{d45_iteration, l_loops};
use crate::agent::sandbox::process_owner::OwnedCommandExt;
use crate::drive::iterate::{
    evidence_source, finding_claim, is_placeholder_evidence, normalize, parse_iteration_sections,
};
use crate::ui::toolstrip::ToolStripSnapshot;
use std::path::Path;

use super::{
    FindingStamp, LOOP_EVIDENCE_REVIEW_INTERVAL, LoopBinaryIdentity, LoopIterLog, LoopState,
    LoopVerifierId, MeasuredCandidateRow, SubmissionLogRow, now_ms,
};

#[cfg(test)]
pub(crate) fn apply_reply(st: &mut LoopState, reply: &str) -> usize {
    apply_reply_with_tools(st, reply, &ToolStripSnapshot::default())
}

pub(crate) fn apply_reply_with_tools(
    st: &mut LoopState,
    reply: &str,
    tools: &ToolStripSnapshot,
) -> usize {
    // Whatever setback this reply's iteration was shown, it has had its chance
    // to act on it; a persisting failure re-arms via the verify/error paths.
    st.last_setback = None;
    st.loop_note = None;
    let non_result = is_non_result_reply(reply);
    let (direction, mut reported, mut hypotheses) = parse_iteration_sections(reply);
    // Prose without the evidence protocol is retained as an unverified lead so
    // the next iteration can validate it, but novelty alone is not progress.
    if reported.is_empty() && hypotheses.is_empty() && direction.trim().is_empty() && !non_result {
        let trimmed = reply.trim();
        if !trimmed.is_empty() {
            hypotheses.push(trimmed.chars().take(1200).collect());
        }
    }

    let reported_count = reported.len();
    let findings_before = st.findings.len();
    let hypotheses_before = st.hypotheses.len();
    let mut fresh_verified = 0;
    let mut substantive_fresh = 0;
    let mut unverified = 0;
    if !non_result {
        for finding in reported.drain(..) {
            let key = normalize(finding_claim(&finding));
            if key.is_empty() {
                continue;
            }
            if evidence_is_admissible(&finding, st.workspace.as_deref(), tools) {
                let is_ledger = is_self_ledger_evidence(&finding);
                if st.seen.insert(key) {
                    // Rows admitted before stamping existed stay unstamped.
                    st.finding_stamps
                        .resize(st.findings.len(), FindingStamp::default());
                    st.findings.push(finding);
                    st.finding_stamps.push(FindingStamp {
                        at_ms: now_ms(),
                        iteration: st.iteration + 1,
                    });
                    fresh_verified += 1;
                    if !is_ledger {
                        substantive_fresh += 1;
                    }
                }
            } else {
                hypotheses.push(finding);
            }
        }
        for hypothesis in hypotheses {
            let key = normalize(finding_claim(&hypothesis));
            if !key.is_empty() && st.seen_hypotheses.insert(key) {
                st.hypotheses.push(hypothesis);
                unverified += 1;
            }
        }
    }

    st.tool_calls_total = st.tool_calls_total.saturating_add(tools.calls);
    st.tool_errors_total = st.tool_errors_total.saturating_add(tools.errors);
    let duplicate_costly_actions = register_costly_actions(st, &tools.costly_actions);
    let unhealthy_tools =
        tools.calls >= 4 && tools.errors.saturating_add(tools.incomplete) * 4 >= tools.calls;
    let credited_fresh = if unhealthy_tools {
        0
    } else {
        substantive_fresh
    };
    let workspace_changed = observe_workspace_change(st);
    let candidate_code_changed = observe_candidate_code_change(st, workspace_changed);
    let outcome_progress = if unhealthy_tools {
        0
    } else {
        tools.outcome_actions.len()
    };
    let novel_outcome_actions = if unhealthy_tools {
        0
    } else {
        register_filtered_outcome_actions(
            st,
            &tools.outcome_actions,
            st.last_candidate_fingerprint.is_some() && !candidate_code_changed,
        )
    };
    // Verified measurement/submission receipts land even when the wider tool
    // chain was error-heavy (a succeeded benchmark is a succeeded benchmark).
    // These execution receipts advance activity clocks, not objective progress.
    let (measured_before, submitted_before) =
        (st.measured_candidates_log.len(), st.submissions_log.len());
    let (novel_verified, novel_submissions) =
        register_verified_outcome_actions(st, &tools.verified_outcome_actions);
    if novel_submissions > 0 {
        st.dry_runs_since_submission = 0;
        st.last_submission_ms = now_ms();
    } else if tools.dry_run_submissions > 0 {
        st.dry_runs_since_submission = st
            .dry_runs_since_submission
            .saturating_add(tools.dry_run_submissions);
    }
    attach_measurement_results(st, tools);
    drain_submission_journal(st);
    let official_progress = reconcile_submission_results(st);
    if official_progress > 0 || novel_submissions > 0 {
        let mut eng = crate::agent::harness::MomentumEngine::from_snapshot(st.momentum.clone());
        let label = if official_progress > 0 {
            "official promoted frontier gain"
        } else {
            "novel live submission dispatched"
        };
        let _ = eng.observe_breakthrough(label);
        st.momentum = eng.snapshot();
    }
    // Blocker-first (podrace): a failed benchmark/verify/validate/submit
    // action or a `VERIFY/DECISION … blocked` checkpoint arms the diagnostic;
    // only a verified receipt clears it — research novelty never does.
    if st.podrace {
        if let Some((_, tail)) = tools.verifier_failures.last() {
            st.verifier_blocked = Some(tail.clone());
        }
        if let Some(diagnostic) = checkpoint_blocked_diagnostic(reply) {
            st.verifier_blocked = Some(diagnostic);
        }
        if !tools.verified_outcome_actions.is_empty() {
            st.verifier_blocked = None;
        }
    }
    // The current tool receipt binds a command and opaque result digest, not
    // candidate bytes, objective, comparable baseline, or an improvement.
    // A new submission id (or timing noise) must not reset objective staleness.
    // Keep execution evidence/counters above; authenticated promoted improvements
    // from this loop's dispatched candidates supply objective progress.
    // A verbatim-restated plan is not progress (Sol restated the same
    // "submit + delegate a moonshot" plan five turns running, overwatch
    // 2026-09-25, while receipts/edits churned): when the reply body is
    // effectively identical to the previous iteration's, this iteration may
    // not reset staleness no matter what else changed. Novel receipts still
    // count for their own clocks (measured/submitted logs above).
    let reply_digest = normalize(reply);
    let restated_same_plan =
        !reply_digest.is_empty() && st.last_reply_digest.as_deref() == Some(reply_digest.as_str());
    st.last_reply_digest = Some(reply_digest);

    // Anti-hiding / anti-micro-churn accounting:
    // 1) Self-authored ledger citations (STATE.md, CHECKPOINT.md, RUNBOARD.md,
    //    README.md, HANDOFF.md) alone cannot mask a stalled loop.
    // 2) Consecutive undeployed/HOLD iterations cannot reset staleness or feed
    //    fake OVERDRIVE momentum.
    // 3) Consecutive micro-tolerance / narrow-topic tunnel iterations must
    //    trigger staleness and structural pivots instead of spinning forever.
    let direction_trimmed = direction.trim();
    let ledger_only_iter = !non_result && fresh_verified > 0 && substantive_fresh == 0;
    if ledger_only_iter {
        st.ledger_only_streak = st.ledger_only_streak.saturating_add(1);
    } else {
        st.ledger_only_streak = 0;
    }
    let hold_iter = !non_result
        && official_progress == 0
        && novel_submissions == 0
        && is_hold_or_undeployed_reply(reply);
    if hold_iter {
        st.hold_streak = st.hold_streak.saturating_add(1);
    } else {
        st.hold_streak = 0;
    }
    let micro_churn_iter = !non_result
        && official_progress == 0
        && novel_submissions == 0
        && is_micro_churn_iteration(
            direction_trimmed,
            &st.findings[findings_before..],
            &st.directions_tried,
        );
    if micro_churn_iter {
        st.tunnel_streak = st.tunnel_streak.saturating_add(1);
    } else {
        st.tunnel_streak = 0;
    }
    let anti_churn_suppressed = st.hold_streak >= super::LOOP_HOLD_WARN_ITERS
        || st.tunnel_streak >= super::LOOP_TUNNEL_WARN_ITERS
        || st.ledger_only_streak >= super::LOOP_LEDGER_ONLY_WARN_ITERS;
    // In tracked code workspaces (non-podrace, non-deli), allow at most one
    // passive read/recon iteration without target source changes or verified
    // executions. On consecutive zero-code iterations, prose-only findings and
    // read-only status outcomes cannot reset staleness.
    let prev_had_zero_code = st
        .log
        .last()
        .is_some_and(|rec| !rec.candidate_code_changed && rec.verified_outcome_actions == 0);
    let consecutive_passive_in_code_repo = !st.podrace
        && !st.deli
        && st.last_candidate_fingerprint.is_some()
        && !candidate_code_changed
        && novel_verified == 0
        && official_progress == 0
        && prev_had_zero_code;

    let credited_progress = if st.podrace
        || restated_same_plan
        || anti_churn_suppressed
        || consecutive_passive_in_code_repo
    {
        official_progress
    } else {
        official_progress
            + credited_fresh
            + novel_outcome_actions
            + usize::from(candidate_code_changed)
    };
    if credited_progress == 0 {
        st.stale_count += 1;
    } else {
        st.stale_count = 0;
        st.stall_pivots = 0;
    }
    // Never cheer a stalled, HOLD-spinning, passive-reading, or micro-tunneling
    // loop on with a runaway tool-call Momentum streak (e.g. OVERDRIVE streak 33).
    if official_progress == 0
        && novel_submissions == 0
        && st.momentum.streak > 0
        && (anti_churn_suppressed
            || consecutive_passive_in_code_repo
            || (!candidate_code_changed && st.stale_count >= st.pivot.max(1)))
    {
        break_fake_momentum(&mut st.momentum);
    }
    if restated_same_plan {
        st.last_setback = Some(l_loops::SAME_PLAN.to_string());
    }
    let direction = direction_trimmed;
    st.iteration_direction = (!direction.is_empty()).then(|| direction.to_string());
    if !direction.is_empty() {
        // A model that repeats its DIRECTION line must not inflate the list —
        // it rides every future prompt (findings already dedup via `seen`).
        let key = normalize(direction);
        if !st.directions_tried.iter().any(|d| normalize(d) == key) {
            st.directions_tried.push(direction.to_string());
        }
    }
    st.iteration += 1;
    // Rows this reply produced carry its iteration number, as the error path's
    // rows (registered after its increment) and the finding stamps already do.
    for row in &mut st.measured_candidates_log[measured_before..] {
        row.iteration = st.iteration;
    }
    for row in &mut st.submissions_log[submitted_before..] {
        row.iteration = st.iteration;
    }
    st.observe_verifier_failure(tools);
    if !st.iteration_spend_reported {
        // No provider count for this turn: estimate the reply.
        st.tokens_spent += est_tokens(reply);
        let out = est_tokens(reply) as u64;
        st.tokens.output = st.tokens.output.saturating_add(out);
        st.tokens.total = st.tokens.total.saturating_add(out);
    }
    let evidence_review = st.iteration.is_multiple_of(LOOP_EVIDENCE_REVIEW_INTERVAL);
    st.log.push(LoopIterLog {
        iteration: st.iteration,
        direction: direction.to_string(),
        new_findings: credited_fresh,
        reported_findings: reported_count,
        unverified_findings: unverified,
        tool_calls: tools.calls,
        tool_errors: tools.errors,
        duplicate_costly_actions,
        outcome_progress,
        novel_outcome_actions,
        verified_outcome_actions: tools.verified_outcome_actions.len(),
        workspace_changed,
        candidate_code_changed,
        evidence_review,
        stale_count: st.stale_count,
        ts_ms: now_ms(),
    });

    if let Some(workspace) = st.workspace.as_deref()
        && let Err(error) = crate::drive::labyrinth::observe_iteration(
            workspace,
            "loop",
            &st.task,
            &st.findings[findings_before..],
            &st.hypotheses[hypotheses_before..],
        )
    {
        eprintln!("[labyrinth] loop observations unavailable: {error}");
    }
    st.snapshot_settlement_plan();

    // The setback's words are the book's pages (`⠘` progress and receipts,
    // `⠇⠑` repeats); the counts ride beside the address as data.
    if non_result {
        st.last_error = Some(reply.trim().chars().take(400).collect());
        st.last_setback = Some(d45_iteration::FALLBACK.to_string());
    } else if unhealthy_tools {
        st.last_setback = Some(format!(
            "{} errors={} calls={}",
            d45_iteration::TOOL_ERRORS,
            tools.errors.saturating_add(tools.incomplete),
            tools.calls
        ));
    } else if st.podrace && !tools.verified_outcome_actions.is_empty() {
        st.last_setback = Some(d45_iteration::RECEIPT.cells());
    } else if credited_progress == 0 && unverified > 0 {
        st.last_setback = Some(format!(
            "{} unverified={unverified}",
            d45_iteration::UNVERIFIED
        ));
    } else if st.podrace && duplicate_costly_actions > 0 {
        st.last_setback = Some(l_loops::UNCHANGED_SUBMISSION.to_string());
    } else if duplicate_costly_actions > 0 {
        st.last_setback = Some(format!(
            "{} duplicate_costly_actions={duplicate_costly_actions}",
            l_loops::COSTLY_REPEAT
        ));
    }
    credited_fresh
}

fn evidence_is_admissible(
    finding: &str,
    workspace: Option<&Path>,
    tools: &ToolStripSnapshot,
) -> bool {
    let Some(source) = evidence_source(finding) else {
        return false;
    };
    if is_placeholder_evidence(source) {
        return false;
    }
    let lower = source.to_ascii_lowercase();
    let successful_tool = tools.calls > tools.errors.saturating_add(tools.incomplete);
    for prefix in ["file:", "artifact:", "benchmark:", "test:"] {
        if lower.starts_with(prefix) {
            let raw_path = &source[prefix.len()..];
            let path = strip_line_suffix(raw_path.trim());
            if path.is_empty() {
                return false;
            }
            let path = Path::new(path);
            let resolved = if path.is_absolute() {
                path.to_path_buf()
            } else {
                workspace.unwrap_or_else(|| Path::new(".")).join(path)
            };
            return resolved.exists();
        }
    }
    if let Some(url) = lower.strip_prefix("url:") {
        return successful_tool && (url.starts_with("https://") || url.starts_with("http://"));
    }
    ["command:", "tool:"].iter().any(|prefix| {
        lower.starts_with(prefix) && source[prefix.len()..].trim().len() >= 3 && successful_tool
    })
}

/// True when a finding's `[evidence: ...]` tag cites a self-authored markdown,
/// status, handoff, checkpoint, runboard, or scratch note file rather than
/// primary source code or a benchmark/test receipt.
pub(crate) fn is_self_ledger_evidence(finding: &str) -> bool {
    let Some(source) = evidence_source(finding) else {
        return false;
    };
    let lower = source.trim().to_ascii_lowercase();
    let raw = if let Some(rest) = lower.strip_prefix("file:") {
        rest.trim()
    } else if let Some(rest) = lower.strip_prefix("artifact:") {
        rest.trim()
    } else {
        return false;
    };
    let path = strip_line_suffix(raw).replace('\\', "/");
    let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let Some(base) = segs.pop() else {
        return false;
    };
    let is_prose_ext = matches!(
        base.rsplit_once('.').map(|(_, ext)| ext),
        Some("md" | "markdown" | "txt" | "log" | "out" | "err" | "rst")
    );
    if !is_prose_ext {
        return false;
    }
    if segs.iter().any(|seg| {
        matches!(
            *seg,
            "docs" | "doc" | "notes" | "memory" | "reports" | "logs" | "apprenticeship" | "roam"
        )
    }) {
        return true;
    }
    [
        "state",
        "checkpoint",
        "runboard",
        "handoff",
        "readme",
        "review",
        "loop",
        "progress",
        "changelog",
        "notes",
        "ground_truth",
    ]
    .iter()
    .any(|prefix| base.starts_with(prefix))
}

/// True when an iteration reply explicitly declares an undeployed / unpreviewed
/// `HOLD` state (e.g. stacking offline candidate patches without shipping or
/// verifying them in the live target).
pub(crate) fn is_hold_or_undeployed_reply(reply: &str) -> bool {
    let lower = reply.to_ascii_lowercase();
    let hold_markers = [
        "remains hold",
        "still hold",
        "hold ·",
        "hold,",
        "hold.",
        "hold —",
        "hold -",
        "nothing deployed",
        "no deployment",
        "not deployed",
        "no game runs",
        "no preview",
        "unpreviewed",
        "offline only",
        "unshipped",
    ];
    if !hold_markers.iter().any(|m| lower.contains(m)) {
        return false;
    }
    if lower.contains("deployed")
        && ![
            "nothing deployed",
            "not deployed",
            "no deployment",
            "un-deployed",
        ]
        .iter()
        .any(|neg| lower.contains(neg))
    {
        return false;
    }
    true
}

/// Pure domain-agnostic signal for fine physical/pixel/parametric tolerance
/// micro-tweaking or proliferating versioned micro-probes (`_v12`..`_v108`).
pub(crate) fn has_micro_tolerance_signal(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    for phrase in [
        "sub-millimet",
        "submillimet",
        "sub-pixel",
        "subpixel",
        "micro-tweak",
        "micro tweak",
        "micro-adjust",
        "micro adjust",
        "tolerance",
        "clearance",
        "setback",
        "10⁻",
    ] {
        if lower.contains(phrase) {
            return true;
        }
    }
    // Check numeric + fine unit patterns (`±1 mm`, `2.981 mm`, `0.988 µm`, `54.3 cm³`, `0.5 px`),
    // tiny scientific residuals (`1.8e-13`), and proliferating `_vNN` probe filenames.
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // `_vNN` where NN is 2+ digits followed by non-alnum or end
        if bytes[i] == b'_' && i + 3 < bytes.len() && bytes[i + 1] == b'v' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j >= i + 4 && (j == bytes.len() || !bytes[j].is_ascii_alphanumeric()) {
                return true;
            }
        }
        if bytes[i].is_ascii_digit() {
            let num_start = i;
            let mut j = i;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                j += 1;
            }
            // Scientific negative exponent like `1.8e-12` or `10-13`
            if j + 3 < bytes.len()
                && bytes[j] == b'e'
                && bytes[j + 1] == b'-'
                && bytes[j + 2].is_ascii_digit()
                && bytes[j + 3].is_ascii_digit()
            {
                return true;
            }
            let after_num = j;
            let mut k = after_num;
            if k < bytes.len() && bytes[k] == b' ' {
                k += 1;
            }
            let rest = &lower[k..];
            for unit in ["mm", "µm", "μm", "um", "nm", "cm³", "cm3", "px"] {
                if let Some(after_unit) = rest.strip_prefix(unit) {
                    let boundary = after_unit
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_alphanumeric());
                    let preceded_clean =
                        num_start == 0 || !bytes[num_start - 1].is_ascii_alphabetic();
                    if boundary && preceded_clean {
                        return true;
                    }
                }
            }
            i = after_num;
            continue;
        }
        i += 1;
    }
    false
}

fn direction_content_words(text: &str) -> std::collections::HashSet<String> {
    const STOP: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "from",
        "that",
        "this",
        "into",
        "over",
        "under",
        "across",
        "both",
        "each",
        "without",
        "against",
        "only",
        "while",
        "after",
        "before",
        "more",
        "less",
        "than",
        "same",
        "one",
        "two",
        "all",
        "not",
        "its",
        "their",
        "when",
        "where",
        "instead",
        "rather",
        "through",
        "about",
        "between",
        "measure",
        "check",
        "test",
        "verify",
        "audit",
        "compare",
        "preserve",
        "isolate",
        "keep",
        "make",
        "build",
        "add",
        "fix",
        "using",
        "first",
        "next",
        "still",
        "open",
        "full",
        "real",
        "work",
        "back",
        "turn",
        "line",
        "view",
        "edge",
        "face",
        "path",
        "move",
        "moving",
        "shift",
        "clear",
        "ground",
        "actual",
        "existing",
        "independent",
        "remaining",
        "continuous",
        "separate",
        "single",
        "other",
        "every",
        "three",
        "four",
        "five",
        "entire",
        "whole",
        "local",
        "public",
        "private",
        "shared",
        "common",
        "raised",
        "lower",
        "upper",
        "outer",
        "inner",
        "front",
        "rear",
        "side",
        "west",
        "east",
        "north",
        "south",
        "high",
        "wide",
        "long",
        "short",
        "fast",
        "slow",
    ];
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| w.len() >= 4 && !STOP.contains(w))
        .map(String::from)
        .collect()
}

/// True when `direction` reuses a dominant subject/subsystem word that already
/// appeared in at least 3 of the previous 8 directions.
pub(crate) fn direction_reuses_dominant_topic(
    direction: &str,
    prior_directions: &[String],
) -> bool {
    let words = direction_content_words(direction);
    if words.is_empty() || prior_directions.len() < 3 {
        return false;
    }
    let window_start = prior_directions.len().saturating_sub(8);
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for prev in &prior_directions[window_start..] {
        for w in direction_content_words(prev) {
            *counts.entry(w).or_insert(0) += 1;
        }
    }
    words
        .iter()
        .any(|w| counts.get(w).copied().unwrap_or(0) >= 3)
}

/// True when `direction` repeats a narrow template/variant-clone pattern across
/// recent iterations: at least 2 content words each appear in >=3 of the last 8
/// directions AND at least 4 of those 8 directions share >=2 content words with it.
pub(crate) fn direction_repeats_template_cluster(
    direction: &str,
    prior_directions: &[String],
) -> bool {
    if prior_directions.len() < 5 {
        return false;
    }
    let words = direction_content_words(direction);
    if words.len() < 2 {
        return false;
    }
    let window_start = prior_directions.len().saturating_sub(8);
    let win: Vec<std::collections::HashSet<String>> = prior_directions[window_start..]
        .iter()
        .map(|d| direction_content_words(d))
        .collect();
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for set in &win {
        for w in set {
            *counts.entry(w.clone()).or_insert(0) += 1;
        }
    }
    let saturated_hits = words
        .iter()
        .filter(|w| counts.get(*w).copied().unwrap_or(0) >= 3)
        .count();
    let multi_overlap_dirs = win
        .iter()
        .filter(|set| words.iter().filter(|w| set.contains(*w)).count() >= 2)
        .count();
    saturated_hits >= 2 && multi_overlap_dirs >= 4
}

/// True when an iteration exhibits domain-agnostic micro-tweak / tunnel churn:
/// fine tolerance/micro-unit metrics locked onto the same repeating topic,
/// a wall of >=3 micro-tolerance findings in one iteration after warmup, or
/// repetitive template/variant-clone directions.
pub(crate) fn is_micro_churn_iteration(
    direction: &str,
    admitted_findings: &[String],
    prior_directions: &[String],
) -> bool {
    if direction_repeats_template_cluster(direction, prior_directions) {
        return true;
    }
    let micro_lines = admitted_findings
        .iter()
        .filter(|f| has_micro_tolerance_signal(f))
        .count();
    let micro_any = has_micro_tolerance_signal(direction) || micro_lines > 0;
    if !micro_any {
        return false;
    }
    let dominant = direction_reuses_dominant_topic(direction, prior_directions);
    dominant || (micro_lines >= 3 && prior_directions.len() >= 3)
}

/// True when an operator steer note calls out micro-tweaks, work avoidance,
/// hiding, or scope drift so the loop breaks momentum and forces a pivot.
pub(crate) fn steer_flags_avoidance_or_micro_tweaks(note: &str) -> bool {
    let lower = note.to_ascii_lowercase();
    [
        "micro tweak",
        "micro-tweak",
        "micro adjust",
        "micro-adjust",
        "avoid real work",
        "avoiding work",
        "avoid work",
        "hidey hole",
        "hiding",
        "walk away from",
        "containerize",
        "stop tweaking",
        "stop polishing",
        "doorframe",
        "doorstep",
        "tunnel vision",
        "stop stalling",
        "avoiding effort",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Immediately break a fake tool-call Momentum streak (`OVERDRIVE` / `LOCKED IN`)
/// when a loop is stalled, spinning in HOLD/micro-churn, or corrected by the operator.
pub(crate) fn break_fake_momentum(snap: &mut crate::agent::harness::MomentumSnapshot) {
    if snap.streak == 0 {
        return;
    }
    let mut eng = crate::agent::harness::MomentumEngine::from_snapshot(snap.clone());
    // `record_failure` breaks the combo once `consecutive_failures >= 2`.
    let _ = eng.observe_tool(false);
    if eng.snapshot().streak > 0 {
        let _ = eng.observe_tool(false);
    }
    *snap = eng.snapshot();
}

/// Auto-pause reason when an autonomous loop ignores repeated anti-hiding /
/// anti-micro-tweak warnings and keeps burning tokens in a HOLD or tunnel spiral.
pub(crate) fn anti_churn_pause_reason(st: &LoopState) -> Option<String> {
    if st.max_hold_streak > 0 && st.hold_streak >= st.max_hold_streak {
        return Some(format!(
            "{} consecutive undeployed/HOLD iterations — refusing to burn further tokens on unshipped drafts; unblock or `/loop resume` explicitly",
            st.hold_streak
        ));
    }
    if st.max_tunnel_streak > 0 && st.tunnel_streak >= st.max_tunnel_streak {
        return Some(format!(
            "{} consecutive micro-tweak/tunnel iterations without graduating to a new milestone — inspect scope and steer or `/loop resume` explicitly",
            st.tunnel_streak
        ));
    }
    None
}

fn strip_line_suffix(path: &str) -> &str {
    let Some((base, suffix)) = path.rsplit_once(':') else {
        return path;
    };
    if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit() || c == '-') {
        base
    } else {
        path
    }
}

fn is_non_result_reply(reply: &str) -> bool {
    let lower = reply.to_ascii_lowercase();
    [
        "club returned an empty reply",
        "no text and no tool calls",
        "finish_reason=length",
        "driver is not reachable",
        "worker vanished",
        "stopped before another paid provider request",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(crate) fn register_costly_actions(st: &mut LoopState, actions: &[String]) -> usize {
    const MAX_ACTIONS: usize = 512;
    let mut duplicates = 0;
    for action in actions {
        if st.costly_actions_seen.contains(action) {
            duplicates += 1;
        } else {
            st.costly_actions_seen.push(action.clone());
        }
    }
    if st.costly_actions_seen.len() > MAX_ACTIONS {
        let drop = st.costly_actions_seen.len() - MAX_ACTIONS;
        st.costly_actions_seen.drain(..drop);
    }
    duplicates
}

/// Admit each successful outcome fingerprint once across the run. The bounded
/// ledger lets a genuinely new mutation/verification/submission/status result
/// reset a stall while repeated polling of the same receipt remains stale.
pub(crate) fn register_outcome_actions(st: &mut LoopState, actions: &[String]) -> usize {
    register_filtered_outcome_actions(st, actions, false)
}

/// Like [`register_outcome_actions`], but when `ignore_untracked_mutations` is
/// true (tracked code workspace with `!candidate_code_changed`), `mutation:*`
/// tool calls that only wrote notes/docs/roam/scratch files cannot spoof code
/// progress and reset `stale_count`.
pub(crate) fn register_filtered_outcome_actions(
    st: &mut LoopState,
    actions: &[String],
    ignore_untracked_mutations: bool,
) -> usize {
    const MAX_ACTIONS: usize = 512;
    let mut novel = 0;
    for action in actions {
        if ignore_untracked_mutations && action.starts_with("mutation:") {
            continue;
        }
        if !st.outcome_actions_seen.contains(action) {
            st.outcome_actions_seen.push(action.clone());
            novel += 1;
        }
    }
    if st.outcome_actions_seen.len() > MAX_ACTIONS {
        let drop = st.outcome_actions_seen.len() - MAX_ACTIONS;
        st.outcome_actions_seen.drain(..drop);
    }
    novel
}

/// Register verified measurement/submission receipts through the shared
/// outcome ledger (a repeated identical receipt is not a new execution) and
/// advance the run's `measured_candidates` / `submissions` counters. Returns
/// the novel receipts and how many of them were submissions.
pub(crate) fn register_verified_outcome_actions(
    st: &mut LoopState,
    receipts: &[String],
) -> (usize, usize) {
    const MAX_ACTIONS: usize = 512;
    let mut novel = 0;
    let mut novel_submissions = 0;
    let mut novel_measured = Vec::new();
    for receipt in receipts {
        if st.outcome_actions_seen.contains(receipt) {
            continue;
        }
        st.outcome_actions_seen.push(receipt.clone());
        novel += 1;
        if receipt.starts_with("submitted:") {
            novel_submissions += 1;
        } else {
            novel_measured.push(receipt);
        }
    }
    if st.outcome_actions_seen.len() > MAX_ACTIONS {
        let drop = st.outcome_actions_seen.len() - MAX_ACTIONS;
        st.outcome_actions_seen.drain(..drop);
    }
    let measured_new = novel - novel_submissions;
    st.measured_candidates = st.measured_candidates.saturating_add(measured_new);
    st.measured_candidates_n = st.measured_candidates;
    st.submissions = st.submissions.saturating_add(novel_submissions);
    // One row per novel measurement: a re-run with a new result is a new row,
    // a repeated identical receipt is not.
    for receipt in novel_measured {
        st.measured_candidates_log
            .push(measured_row_from_receipt(st, receipt));
    }
    (novel, novel_submissions)
}

/// Give this iteration's new measured rows their result excerpt and wall
/// time from the tool strip, matched by the row's command.
pub(crate) fn attach_measurement_results(st: &mut LoopState, tools: &ToolStripSnapshot) {
    for measured in &tools.measurement_results {
        let command = measured
            .receipt
            .split(":result=")
            .next()
            .unwrap_or(&measured.receipt);
        if let Some(row) = st
            .measured_candidates_log
            .iter_mut()
            .rev()
            .find(|row| row.result.is_none() && row.verifier.command == command)
        {
            if row.local_score.is_none() {
                let (score, _) = crate::drive::labyrinth::search_wheel::parse_score_and_components(
                    &measured.excerpt,
                );
                row.local_score = score;
            }
            row.result = Some(measured.excerpt.clone());
            row.elapsed_ms = measured.elapsed_ms;
        }
    }
}

pub(crate) fn loop_binary_identity() -> LoopBinaryIdentity {
    if let Some(id) = crate::agent::harness::run_identity::current() {
        return LoopBinaryIdentity {
            sha256: id.build.executable_sha256.clone(),
            source_digest: id.build.cockpit_source_sha256.clone(),
            build_info: Some(format!(
                "{} {}",
                id.build.toolchain.rustc, id.build.toolchain.profile
            )),
        };
    }
    if let Ok(build) = crate::agent::harness::run_identity::static_identity() {
        return LoopBinaryIdentity {
            sha256: build.executable_sha256.clone(),
            source_digest: build.cockpit_source_sha256.clone(),
            build_info: Some(format!(
                "{} {}",
                build.toolchain.rustc, build.toolchain.profile
            )),
        };
    }
    LoopBinaryIdentity {
        sha256: crate::agent::harness::run_identity::source_sha256().to_string(),
        source_digest: crate::agent::harness::run_identity::source_sha256().to_string(),
        build_info: None,
    }
}

pub(crate) fn refresh_binary(st: &mut LoopState) {
    let next = loop_binary_identity();
    match &st.binary {
        Some(cur) if cur.sha256 == next.sha256 && cur.source_digest == next.source_digest => {}
        _ => st.binary = Some(next),
    }
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(crate::agent::harness::GIT_NO_WORKSPACE_EXEC)
        .args(args)
        .current_dir(dir)
        .output_owned()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

fn measured_row_from_receipt(st: &LoopState, receipt: &str) -> MeasuredCandidateRow {
    let ws = st.workspace.as_deref();
    let candidate_sha = ws
        .map(|d| git_out(d, &["write-tree"]))
        .filter(|s| !s.is_empty())
        .or_else(|| ws.map(|d| git_out(d, &["rev-parse", "HEAD"])))
        .unwrap_or_default();
    let base_sha = st.start_rev.clone().unwrap_or_else(|| {
        ws.map(|d| git_out(d, &["rev-parse", "HEAD"]))
            .unwrap_or_default()
    });
    let command = receipt
        .split(":result=")
        .next()
        .unwrap_or(receipt)
        .to_string();
    let digest = crate::knowledge::cut::sha256_hex(command.as_bytes());
    MeasuredCandidateRow {
        iteration: st.iteration,
        utc: unix_utc(),
        candidate_sha,
        base_sha,
        local_score: None,
        units: Some("as_printed".into()),
        verifier: LoopVerifierId {
            command,
            sha256: digest,
        },
        binary: st.binary.clone().unwrap_or_else(loop_binary_identity),
        result: None,
        elapsed_ms: None,
    }
}

fn unix_utc() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

pub(crate) fn drain_submission_journal(st: &mut LoopState) {
    let pending = crate::agent::tools::submit_identity::drain_workspace_journal(
        st.workspace.as_deref(),
        &st.id,
    );
    if pending.is_empty() {
        return;
    }
    for row in pending {
        st.submissions_log.push(SubmissionLogRow {
            iteration: st.iteration,
            utc: row.utc,
            tool: row.tool,
            commit_or_patch_sha: row.commit_or_patch_sha,
            note_file_sha256: row.note_file_sha256,
            model: row.model,
            harness: row.harness,
            exit_code: row.exit_code,
            platform_response_excerpt: row.platform_response_excerpt,
            outcome: row.outcome,
        });
        // Attempts are diagnostics, not verified receipts. The existing
        // register_verified_outcome_actions path owns deduplicated counting.
    }
}

/// Reconcile persisted API results without another watcher, network request,
/// or model-text parser. An observed ID must belong to this loop's dispatch.
pub(crate) fn reconcile_submission_results(st: &mut LoopState) -> usize {
    let Some(workspace) = st.workspace.as_deref() else {
        return 0;
    };
    let results = match crate::agent::harness::cartridges::active()
        .map_or(Ok(Vec::new()), |cartridge| {
            cartridge.hooks().terminal_results(workspace)
        }) {
        Ok(results) => results,
        Err(error) => {
            st.verifier_blocked = Some(error);
            return 0;
        }
    };
    let mut improvements = 0;
    for row in results {
        if row.dispatch_owner.as_deref() != Some(st.id.as_str()) {
            continue;
        }
        let Some(official) = &row.official else {
            continue;
        };
        let previous = st
            .submission_results
            .iter()
            .position(|r| r.submission_id == row.submission_id);
        let was_improved = previous
            .and_then(|i| st.submission_results[i].official.as_ref())
            .is_some_and(|r| r.promoted_improvement());
        improvements += usize::from(official.promoted_improvement() && !was_improved);
        if previous.is_none() {
            register_verified_outcome_actions(st, &[format!("submitted:{}", row.submission_id)]);
        }
        if let Some(i) = previous {
            st.submission_results[i] = row;
        } else {
            st.submission_results.push(row);
        }
    }
    improvements
}

/// The reply's checkpoint declared a blocked verification path — a line
/// starting `VERIFY` / `DECISION` (case-insensitive) that also says
/// `blocked`. The rest of the line (≤200 chars, squashed) is the diagnostic
/// the next iteration must resolve or escalate.
fn checkpoint_blocked_diagnostic(reply: &str) -> Option<String> {
    reply.lines().find_map(|line| {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !lower.contains("blocked") {
            return None;
        }
        let rest = ["verify", "decision"]
            .iter()
            .find_map(|keyword| lower.strip_prefix(keyword))?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        // The keyword occupies `trimmed.len() - rest.len()` bytes; the
        // diagnostic is everything after it.
        let diagnostic = trimmed
            .get(trimmed.len() - rest.len()..)
            .unwrap_or(trimmed)
            .trim();
        let diagnostic = if diagnostic.is_empty() {
            trimmed
        } else {
            diagnostic
        };
        Some(
            diagnostic
                .split_whitespace()
                .collect::<Vec<&str>>()
                .join(" ")
                .chars()
                .take(200)
                .collect(),
        )
    })
}

/// Compare the actual workspace state (Git repo, nested child Git repo, or
/// non-Git filesystem snapshot) with the preceding iteration so loop progress
/// and no-edit detection still work in wrapper workspaces like `comps/snarks/`.
pub(crate) fn observe_workspace_change(st: &mut LoopState) -> bool {
    let current = st
        .workspace
        .as_deref()
        .and_then(crate::agent::harness::workspace_activity_fingerprint);
    let changed = matches!(
        (st.last_workspace_fingerprint, current),
        (Some(before), Some(after)) if before != after
    );
    if current.is_some() {
        st.last_workspace_fingerprint = current;
    }
    changed
}

/// Compare actual candidate/editable source code inside the Git or competition
/// repository (excluding markdown notes, `memory/`, `HANDOFF.md`, and outside
/// scratch folders) with the preceding iteration. Falls back to
/// `workspace_changed` when the workspace has no Git repository.
pub(crate) fn observe_candidate_code_change(st: &mut LoopState, workspace_changed: bool) -> bool {
    let current = st
        .workspace
        .as_deref()
        .and_then(|ws| crate::agent::harness::candidate_source_fingerprint_for_task(ws, &st.task));
    let Some(after) = current else {
        return workspace_changed;
    };
    let changed = matches!(st.last_candidate_fingerprint, Some(before) if before != after);
    st.last_candidate_fingerprint = Some(after);
    changed
}

/// Bound a `git diff --stat` for prompt injection: keep the leading file
/// lines and the trailing summary line, eliding the middle — a wide refactor
/// must not flood the iteration prompt.
pub(crate) fn clip_diff_stat(stat: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = stat.lines().collect();
    if lines.len() <= max_lines {
        return stat.to_string();
    }
    let shown = max_lines.saturating_sub(2).max(1);
    let omitted = lines.len().saturating_sub(shown + 1);
    let mut out = lines[..shown].join("\n");
    out.push_str(&format!("\n … ({omitted} more files)\n"));
    out.push_str(lines[lines.len() - 1]);
    out
}

/// Which budget (if any) is exhausted — the loop pauses when one is hit.
pub(crate) fn budget_tripped(st: &LoopState) -> Option<String> {
    if st.max_iters > 0 && st.iteration >= st.max_iters {
        return Some(format!("max iterations ({})", st.max_iters));
    }
    if st.token_budget > 0 && st.tokens_spent >= st.token_budget {
        return Some(format!("token budget (~{})", st.token_budget));
    }
    if st.deadline_secs > 0 {
        let elapsed = now_ms().saturating_sub(st.started_ms) / 1000;
        if elapsed >= st.deadline_secs {
            return Some(format!("deadline ({}s)", st.deadline_secs));
        }
    }
    None
}

pub(crate) fn stall_limit_reached(st: &LoopState) -> bool {
    st.stall_stop > 0 && st.stale_count >= st.stall_stop
}

pub(crate) fn says_done(reply: &str) -> bool {
    reply.lines().any(|l| {
        let t = l
            .trim()
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
        t.eq_ignore_ascii_case("LOOP_DONE") || t.eq_ignore_ascii_case("LOOPDONE")
    })
}

/// Whether an operator note asks the run itself to wrap up or stop. Only such
/// a note lets a done claim end a loop that has no acceptance command; any
/// other note (a hint, a pasted submission write-up, "stop the S5247
/// research") leaves the run going.
pub(crate) fn asks_wrap_up(note: &str) -> bool {
    let lower = note.to_lowercase().replace('’', "'");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let at = |i: usize| words.get(i).copied();
    let run = |w: Option<&str>| {
        matches!(
            w,
            Some("loop" | "looping" | "run" | "running" | "session" | "comp" | "competition")
        )
    };
    words.iter().enumerate().any(|(i, &w)| match w {
        "wrapup" => true,
        "wrap" => at(i + 1) == Some("up") || at(i + 2) == Some("up"),
        "stop" | "end" => {
            let negated = i > 0
                && matches!(
                    words[i - 1],
                    "don't" | "dont" | "not" | "never" | "no" | "won't" | "wont"
                );
            let whole_run = match at(i + 1) {
                None => w == "stop",
                Some("now" | "here" | "there" | "after" | "once" | "when" | "it" | "please") => {
                    w == "stop"
                }
                Some("the" | "this" | "your") => run(at(i + 2)),
                next => run(next),
            };
            !negated && whole_run
        }
        _ => false,
    })
}

/// Rough token estimate (≈4 chars/token) for the cumulative budget guard.
pub(crate) fn est_tokens(s: &str) -> usize {
    s.len() / 4
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/loop_ctl/evidence__tests.rs"]
mod tests;
