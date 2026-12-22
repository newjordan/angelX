//! Single-agent turn execution: `run_turn`. Everything the turn tells the
//! model goes through the book of behaviors (`harness/book/`) as a braille
//! warpath; this file gathers the facts and dispatches the work.
pub(crate) mod background;

mod classify;
mod competition;
pub(crate) mod dispatch;
mod effort_leg;
mod number_sweep;
mod provider_failure;
mod reasoning;
pub(crate) mod research;
mod silence_guard;
mod tools_in_flight;
mod verify;

use super::*;

pub(crate) use classify::*;
pub(crate) use competition::*;
pub(crate) use dispatch::*;
use provider_failure::{FailureClass, FailureContext, decide_failure, leg_note, leg_parts};
pub(crate) use reasoning::*;
use tools_in_flight::ToolsInFlight;
pub(crate) use verify::*;

pub(crate) const UNPRODUCTIVE_REDIRECT_HOPS: usize = 16;

fn configured_unproductive_escalate(metered_sota: bool, competition: bool) -> usize {
    let _ = (metered_sota, competition);
    env_usize("ANGEL_UNPRODUCTIVE_STREAK_ESCALATE", 8)
}

macro_rules! turn_counters {
    (
        $markup_replies:expr_2021,
        $spin:expr_2021,
        $err_streak:expr_2021,
        $duplicate_inspection_results:expr_2021,
        $duplicate_inspection_bytes_saved:expr_2021,
        $actions:expr_2021 $(,)?
    ) => {{
        let actions: ActionCapsuleMetrics = $actions;
        crate::knowledge::experience::TurnCounters {
            markup_replies: $markup_replies,
            spin: $spin,
            err_streak: $err_streak,
            duplicate_inspection_results: $duplicate_inspection_results,
            duplicate_inspection_bytes_saved: $duplicate_inspection_bytes_saved,
            aged_inspection_results: 0,
            aged_inspection_bytes_saved: 0,
            eager_offload_results: 0,
            eager_offload_bytes_saved: 0,
            post_edit_diagnostic_attempts: 0,
            post_edit_diagnostic_findings: 0,
            post_edit_diagnostic_failures: 0,
            post_edit_diagnostic_paths_skipped: 0,
            post_edit_diagnostic_output_bytes: 0,
            post_edit_diagnostic_elapsed_ms: 0,
            tool_argument_shrinks: 0,
            tool_argument_strings_shrunk: 0,
            tool_argument_bytes_saved: 0,
            repeated_inspections: 0,
            code_mode_calls: 0,
            code_mode_nested_calls: 0,
            code_mode_nested_output_bytes: 0,
            code_mode_policy_rejections: 0,
            code_mode_recipe_calls: 0,
            task_recon_context_bytes: 0,
            code_mode_schema_tokens: 0,
            request_overflows: 0,
            cache_control_requests: 0,
            cache_read_input_tokens: 0,
            cache_write_input_tokens: 0,
            cache_read_accounting_responses: 0,
            cache_write_accounting_responses: 0,
            unverified_completion_claims: 0,
            discovered_tool_schema_failures: 0,
            skill_hints: 0,
            provider_truncation_retries: 0,
            provider_truncation_episodes: 0,
            provider_truncation_retained_partials: 0,
            provider_truncation_recoveries: 0,
            provider_truncation_failures: 0,
            action_operations: actions.operations,
            action_previews: actions.previews,
            action_denied: actions.denied,
            action_preflight_us: actions.preflight_us,
            action_approval_wait_ms: actions.approval_wait_ms,
            tool_errors_by_class: crate::knowledge::experience::ToolErrorClasses::default(),
            action_exec_ms: actions.action_exec_ms,
        }
    }};
}

pub fn run_turn(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
) -> Result<String, String> {
    run_turn_observed(club, registry, history, cancel, max_hops, events)
        .map(|outcome| outcome.answer)
        .map_err(|failure| failure.message)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TurnStopReason {
    Answer,
    Interrupt,
    IdleTimeout,
    Deadline,
    MaxHops,
    ExecutionBlocked,
    CaptureFailure,
    CheckpointFailure,
    ProviderError,
    Declined,
    NeedsPro,
}

impl TurnStopReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Answer => "answer",
            Self::Interrupt => "interrupt",
            Self::IdleTimeout => "idle_timeout",
            Self::Deadline => "deadline",
            Self::MaxHops => "max_hops",
            Self::ExecutionBlocked => "execution_blocked",
            Self::CaptureFailure => "capture_failure",
            Self::CheckpointFailure => "checkpoint_failure",
            Self::ProviderError => "provider_error",
            Self::Declined => "declined",
            Self::NeedsPro => "needs_pro",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StopFlags {
    pub(crate) interrupted: bool,
    pub(crate) deadline_reached: bool,
    pub(crate) max_hops_reached: bool,
}

impl StopFlags {
    const NONE: Self = Self {
        interrupted: false,
        deadline_reached: false,
        max_hops_reached: false,
    };
}

impl TurnStopReason {
    pub(crate) fn flags(self) -> Option<StopFlags> {
        let flags = |interrupted, deadline_reached, max_hops_reached| {
            Some(StopFlags {
                interrupted,
                deadline_reached,
                max_hops_reached,
            })
        };
        match self {
            Self::Answer => flags(false, false, false),
            Self::Interrupt | Self::NeedsPro => flags(true, false, false),
            Self::Deadline => flags(true, true, false),
            Self::MaxHops => flags(true, false, true),
            Self::ExecutionBlocked
            | Self::CaptureFailure
            | Self::CheckpointFailure
            | Self::ProviderError
            | Self::Declined => flags(false, false, false),
            Self::IdleTimeout => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Retag {
    OperatorKill,
    IdleTimeout,
}

impl Retag {
    fn reason(self) -> TurnStopReason {
        match self {
            Self::OperatorKill => TurnStopReason::Interrupt,
            Self::IdleTimeout => TurnStopReason::IdleTimeout,
        }
    }

    fn flags(self, ended: StopFlags) -> StopFlags {
        match self {
            Self::OperatorKill => StopFlags {
                interrupted: true,
                ..ended
            },
            Self::IdleTimeout => ended,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TurnOutcome {
    pub(crate) reward_binding: Option<super::rollout::RewardReceipt>,
    pub(crate) answer: String,
    pub(crate) stop_notice: Option<String>,
    pub(crate) stop_reason: TurnStopReason,
    pub(crate) hops: usize,
    pub(crate) interrupted: bool,
    pub(crate) deadline_reached: bool,
    pub(crate) max_hops_reached: bool,
    pub(crate) acceptance: Option<TaskAcceptanceTelemetry>,
    pub(crate) rollout_id: Option<String>,
    pub(crate) timing: Option<TaskTimingTelemetry>,
    pub(crate) tools: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct TaskAcceptanceTelemetry {
    pub(crate) schema: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) command_sha256: String,
    pub(crate) armed: bool,
    pub(crate) baseline_result: &'static str,
    pub(crate) baseline_passed: bool,
    pub(crate) baseline_ms: u128,
    pub(crate) post_checks: u64,
    pub(crate) post_ms: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_post_result: Option<&'static str>,
    pub(crate) terminal_passed: bool,
    pub(crate) completion_source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rendered_output: Option<RenderedOutputAcceptance>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct RenderedOutputAcceptance {
    pub(crate) schema: &'static str,
    pub(crate) state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) limitation: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) checked_revision_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) current_revision_sha256: Option<String>,
}

impl TaskAcceptanceTelemetry {
    pub(crate) fn task_accepted(&self) -> bool {
        match &self.rendered_output {
            Some(rendered) => self.terminal_passed && rendered.state == "accepted",
            None => self.terminal_passed,
        }
    }
}

impl RenderedOutputAcceptance {
    pub(crate) const SCHEMA: &'static str = "angel-rendered-acceptance/v1";
    pub(crate) const EXTERNAL_LIMITATION: &'static str = "trusted external verification cannot distinguish rendered-output acceptance from unit/build success";

    pub(crate) fn unverified_from_external_only() -> Self {
        Self {
            schema: Self::SCHEMA,
            state: "unverified",
            limitation: Some(Self::EXTERNAL_LIMITATION),
            checked_revision_sha256: None,
            current_revision_sha256: None,
        }
    }

    pub(crate) fn bind_revision(
        mut self,
        checked: Option<String>,
        current: Option<String>,
    ) -> Self {
        if let (Some(checked_sha), Some(current_sha)) = (checked.as_deref(), current.as_deref())
            && checked_sha != current_sha
        {
            self.state = "stale";
        }
        self.checked_revision_sha256 = checked;
        self.current_revision_sha256 = current;
        self
    }
}

fn rendered_requirement_active() -> bool {
    env_flag("ANGEL_TASK_RENDERED_REQUIREMENT", false)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct TaskTimingTelemetry {
    pub(crate) schema: &'static str,
    pub(crate) model_ms: u128,
    pub(crate) model_calls: u64,
    pub(crate) model_retry_ms: u128,
    pub(crate) model_retries: u64,
    pub(crate) tool_ms: u128,
    pub(crate) tool_calls: u64,
    pub(crate) tool_errors: u64,
    pub(crate) tool_max_ms: u128,
    pub(crate) tool_max_name: Option<String>,
    pub(crate) background: background::BackgroundTelemetry,
    pub(crate) other_ms: u128,
    pub(crate) wall_ms: u128,
    pub(crate) envelope_wall_ms: Option<u128>,
    pub(crate) startup_shutdown_ms: Option<u128>,
    pub(crate) startup_ms: u128,
    pub(crate) shutdown_ms: u128,
    pub(crate) startup: serde_json::Value,
    pub(crate) tool_overhead_ms: u128,
    pub(crate) serial_overhead_ms: u128,
    pub(crate) residual_ms: u128,
    pub(crate) overlap_ms: u128,
    pub(crate) spans: serde_json::Value,
    pub(crate) calls: std::sync::Arc<serde_json::Value>,
}

#[derive(Default)]
pub(crate) struct TaskTimingAccumulator {
    background: background::Meter,
    model_ms: u128,
    model_calls: u64,
    model_retry_ms: u128,
    model_retries: u64,
    tool_ms: u128,
    tool_calls: u64,
    tool_errors: u64,
    tool_max_ms: u128,
    tool_max_name: Option<String>,
    tool_member_ms: u128,
    model_samples: Vec<serde_json::Value>,
    call_first_delta: Option<u128>,
    call_first_answer: Option<u128>,
    call_last_delta: Option<u128>,
    call_max_idle_ms: u128,
    call_start_ms: u128,
    retry_pending: bool,
    first_visible: Option<u128>,
    first_answer: Option<u128>,
    first_action: Option<u128>,
    last_tool_end: Option<u128>,
}

impl TaskTimingAccumulator {
    fn finish_with_history(&self, elapsed: u128, history: &[ChatMsg]) -> TaskTimingTelemetry {
        background::observe(history);
        self.finish(elapsed)
    }

    fn note_model_span(&mut self, start: u128, end: u128) {
        let id = self.model_samples.len();
        let retry_of = self.retry_pending.then(|| id.checked_sub(1)).flatten();
        self.model_samples.push(serde_json::json!({
            "id":id,"start":start,"end":end,"ms":end.saturating_sub(start),
            "retry_of":retry_of,
            "first_delta_ms":self.call_first_delta.map(|t| t.saturating_sub(start)),
            "first_visible_ms":self.call_first_delta.map(|t| t.saturating_sub(start)),
            "ttft_ms":self.call_first_delta.map(|t| t.saturating_sub(start)),
            "first_answer_token_ms":self.call_first_answer.map(|t| t.saturating_sub(start)),
            "stream_ms":self.call_first_delta.map(|t| end.saturating_sub(t)),
            "longest_silence_ms":self.call_max_idle_ms.max(end.saturating_sub(self.call_last_delta.unwrap_or(start))),
            "idle_max_ms":self.call_max_idle_ms.max(end.saturating_sub(self.call_last_delta.unwrap_or(start)))
        }));
        self.retry_pending = false;
    }

    fn note_answer(&mut self, elapsed: u128) {
        self.first_answer.get_or_insert(elapsed);
        self.call_first_answer.get_or_insert(elapsed);
        self.note_visible(elapsed);
    }

    fn note_visible(&mut self, elapsed: u128) {
        self.first_visible.get_or_insert(elapsed);
        self.call_first_delta.get_or_insert(elapsed);
        self.call_max_idle_ms = self
            .call_max_idle_ms
            .max(elapsed.saturating_sub(self.call_last_delta.unwrap_or(self.call_start_ms)));
        self.call_last_delta = Some(elapsed);
    }

    pub(crate) fn note_model_wait(&mut self, waited: Duration) {
        self.model_ms = self.model_ms.saturating_add(waited.as_millis());
        self.model_calls = self.model_calls.saturating_add(1);
    }

    pub(crate) fn note_model_retry_wait(&mut self, waited: Duration) {
        self.model_ms = self.model_ms.saturating_add(waited.as_millis());
        self.model_retry_ms = self.model_retry_ms.saturating_add(waited.as_millis());
        self.model_retries = self.model_retries.saturating_add(1);
        self.retry_pending = true;
    }

    pub(crate) fn note_tool_batch(&mut self, waited: Duration) {
        self.tool_ms = self.tool_ms.saturating_add(waited.as_millis());
    }

    pub(crate) fn note_tool_call(&mut self, name: &str, waited: Duration) {
        let ms = waited.as_millis();
        if ms > self.tool_max_ms {
            self.tool_max_ms = ms;
            self.tool_max_name = Some(name.to_string());
        }
    }

    pub(crate) fn note_tool_result(&mut self, executed: bool, errored: bool) {
        if executed {
            self.tool_calls = self.tool_calls.saturating_add(1);
        }
        if errored {
            self.tool_errors = self.tool_errors.saturating_add(1);
        }
    }

    pub(crate) fn finish(&self, turn_elapsed_ms: u128) -> TaskTimingTelemetry {
        let mut result = TaskTimingTelemetry {
            schema: "angel-task-timing/v2",
            background: self.background.snapshot(),
            model_ms: self.model_ms,
            model_calls: self.model_calls,
            model_retry_ms: self.model_retry_ms,
            model_retries: self.model_retries,
            tool_ms: self.tool_ms,
            tool_calls: self.tool_calls,
            tool_errors: self.tool_errors,
            tool_max_ms: self.tool_max_ms,
            tool_max_name: self.tool_max_name.clone(),
            wall_ms: turn_elapsed_ms,
            envelope_wall_ms: None,
            startup_shutdown_ms: None,
            startup_ms: 0,
            shutdown_ms: 0,
            startup: serde_json::json!({}),
            tool_overhead_ms: self.tool_ms.saturating_sub(self.tool_member_ms),
            serial_overhead_ms: 0,
            residual_ms: turn_elapsed_ms
                .saturating_sub(self.model_ms)
                .saturating_sub(self.tool_ms),
            overlap_ms: self
                .model_ms
                .saturating_add(self.tool_ms)
                .saturating_sub(turn_elapsed_ms),
            spans: serde_json::json!({"turn_start":0,
                "first_model_request":self.model_samples.first().map(|v| &v["start"]),
                "first_visible_output":self.first_visible,
                "first_visible_ms":self.first_visible,
                "ttft_ms":self.first_visible,
                "first_answer_token_ms":self.first_answer,
                "longest_silence_ms":self.call_max_idle_ms,
                "first_action":self.first_action,
                "last_tool_end":self.last_tool_end,"turn_end":turn_elapsed_ms}),
            calls: std::sync::Arc::new(serde_json::Value::Object(serde_json::Map::from_iter([
                (
                    "model_calls".to_string(),
                    serde_json::Value::Array(self.model_samples.clone()),
                ),
                (
                    "retry_backoff_ms".to_string(),
                    serde_json::json!(self.model_retry_ms),
                ),
                (
                    "provider_calls".to_string(),
                    serde_json::Value::Array(
                        crate::agent::harness::trajectory::provider_call_samples(),
                    ),
                ),
            ]))),
            other_ms: turn_elapsed_ms
                .saturating_sub(self.model_ms)
                .saturating_sub(self.tool_ms),
        };
        result.refresh_task_lifecycle();
        crate::agent::harness::trajectory::retain_task_timing(&result);
        result
    }
}

impl TaskTimingTelemetry {
    pub(crate) fn refresh_task_lifecycle(&mut self) {
        if let Some((wall, startup, shutdown, phases)) =
            crate::agent::harness::trajectory::task_lifecycle_snapshot()
        {
            self.wall_ms = wall;
            self.envelope_wall_ms = Some(wall);
            self.startup_ms = startup;
            self.shutdown_ms = shutdown;
            self.startup_shutdown_ms = Some(startup + shutdown);
            self.startup = phases;
            let attributed = startup + shutdown + self.model_ms + self.tool_ms;
            self.other_ms = wall.saturating_sub(attributed);
            self.residual_ms = self.other_ms;
            self.overlap_ms = attributed.saturating_sub(wall);
        }
    }
}

fn cut_off_reason(text: &str) -> String {
    text.trim_end()
        .strip_suffix(']')
        .and_then(|text| text.rsplit_once("\n\n["))
        .map(|(_, reason)| reason)
        .filter(|reason| reason.starts_with("response incomplete:"))
        .map_or_else(
            || crate::agent::club::TRUNCATED_OUTPUT_ERR.to_string(),
            str::to_string,
        )
}

fn tool_wall_shares(durations: &[u128], batch_ms: u128) -> Vec<u128> {
    let sum: u128 = durations.iter().sum();
    if sum <= batch_ms {
        return durations.to_vec();
    }
    let mut cumulative = 0;
    let mut previous = 0;
    durations
        .iter()
        .map(|ms| {
            cumulative += ms;
            let boundary = cumulative * batch_ms / sum;
            let share = boundary - previous;
            previous = boundary;
            share
        })
        .collect()
}

impl TurnOutcome {
    fn answer(answer: String, hops: usize) -> Self {
        let flags = TurnStopReason::Answer.flags().unwrap_or(StopFlags::NONE);
        Self {
            answer,
            stop_notice: None,
            stop_reason: TurnStopReason::Answer,
            hops,
            interrupted: flags.interrupted,
            deadline_reached: flags.deadline_reached,
            max_hops_reached: flags.max_hops_reached,
            acceptance: None,
            rollout_id: None,
            tools: Vec::new(),
            timing: None,
            reward_binding: None,
        }
    }

    fn with_stop_notice(mut self, notice: String) -> Self {
        self.stop_notice = Some(notice);
        self
    }

    fn stopped(answer: String, stop_reason: TurnStopReason, hops: usize) -> Self {
        let flags = stop_reason.flags().unwrap_or(StopFlags {
            interrupted: true,
            ..StopFlags::NONE
        });
        Self {
            answer,
            stop_notice: None,
            stop_reason,
            hops,
            interrupted: flags.interrupted,
            deadline_reached: flags.deadline_reached,
            max_hops_reached: flags.max_hops_reached,
            acceptance: None,
            rollout_id: None,
            tools: Vec::new(),
            timing: None,
            reward_binding: None,
        }
    }

    fn flags(&self) -> StopFlags {
        StopFlags {
            interrupted: self.interrupted,
            deadline_reached: self.deadline_reached,
            max_hops_reached: self.max_hops_reached,
        }
    }

    fn retag(&mut self, how: Retag) {
        let flags = how.flags(self.flags());
        self.stop_reason = how.reason();
        self.interrupted = flags.interrupted;
        self.deadline_reached = flags.deadline_reached;
        self.max_hops_reached = flags.max_hops_reached;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TurnFailure {
    pub(crate) message: String,
    pub(crate) stop_reason: TurnStopReason,
    pub(crate) hops: usize,
    pub(crate) interrupted: bool,
    pub(crate) deadline_reached: bool,
    pub(crate) max_hops_reached: bool,
    pub(crate) acceptance: Option<Box<TaskAcceptanceTelemetry>>,
    pub(crate) rollout_id: Option<String>,
}

impl TurnFailure {
    fn new(message: String, stop_reason: TurnStopReason, hops: usize) -> Self {
        let flags = stop_reason.flags().unwrap_or(StopFlags::NONE);
        Self {
            message,
            stop_reason,
            hops,
            interrupted: flags.interrupted,
            deadline_reached: flags.deadline_reached,
            max_hops_reached: flags.max_hops_reached,
            acceptance: None,
            rollout_id: None,
        }
    }

    fn restamp(&mut self, stop_reason: TurnStopReason) {
        let flags = stop_reason.flags().unwrap_or(StopFlags::NONE);
        self.stop_reason = stop_reason;
        self.interrupted = flags.interrupted;
        self.deadline_reached = flags.deadline_reached;
        self.max_hops_reached = flags.max_hops_reached;
    }

    fn flags(&self) -> StopFlags {
        StopFlags {
            interrupted: self.interrupted,
            deadline_reached: self.deadline_reached,
            max_hops_reached: self.max_hops_reached,
        }
    }

    fn retag(&mut self, how: Retag) {
        let flags = how.flags(self.flags());
        self.stop_reason = how.reason();
        self.interrupted = flags.interrupted;
        self.deadline_reached = flags.deadline_reached;
        self.max_hops_reached = flags.max_hops_reached;
    }
}

#[allow(clippy::too_many_arguments)]
fn task_acceptance_snapshot(
    command: Option<&str>,
    armed: bool,
    baseline_result: Option<&'static str>,
    baseline_ms: u128,
    post_checks: u64,
    post_ms: u128,
    last_post_result: Option<&'static str>,
    completion_source: &'static str,
    checked_revision_sha256: Option<String>,
    current_revision_sha256: impl FnOnce() -> Option<String>,
) -> Option<TaskAcceptanceTelemetry> {
    let rendered_output = rendered_requirement_active().then(|| {
        RenderedOutputAcceptance::unverified_from_external_only()
            .bind_revision(checked_revision_sha256, current_revision_sha256())
    });
    if command.is_none() && rendered_output.is_none() {
        return None;
    }
    Some(TaskAcceptanceTelemetry {
        schema: "angel-task-acceptance/v1",
        command_sha256: command
            .map(|command| crate::knowledge::cut::sha256_hex(command.as_bytes()))
            .unwrap_or_default(),
        armed,
        baseline_result: baseline_result.unwrap_or("not_run"),
        baseline_passed: baseline_result == Some("passed"),
        baseline_ms,
        post_checks,
        post_ms,
        last_post_result,
        terminal_passed: last_post_result == Some("passed"),
        completion_source,
        rendered_output,
    })
}

pub(crate) fn run_turn_observed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
) -> Result<TurnOutcome, TurnFailure> {
    run_turn_steered_observed(
        club, registry, history, cancel, max_hops, events, None, None, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_delegate_turn_observed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    task_binding: &TaskRolloutBindingV1,
    checkpoint: &dyn Fn(&[ChatMsg]) -> Result<(), String>,
) -> Result<TurnOutcome, TurnFailure> {
    run_turn_steered_observed(
        club,
        registry,
        history,
        cancel,
        max_hops,
        events,
        None,
        Some(TaskCaptureContext {
            binding: task_binding,
            requested_driver: None,
        }),
        Some(checkpoint),
    )
}

#[derive(Clone, Copy)]
struct TaskCaptureContext<'a> {
    binding: &'a TaskRolloutBindingV1,
    requested_driver: Option<&'a str>,
}

fn deliver_job_completions(
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    events: &mpsc::Sender<TurnEvent>,
) -> bool {
    let finished = crate::agent::tools::proc::take_completions(
        &registry.workspace_boundary().canonical_root,
        8,
    );
    if finished.is_empty() {
        return false;
    }
    for job in &finished {
        let _ = events.send(TurnEvent::Notice(job.task_message()));
    }
    history.push(ChatMsg::harness(format!(
        "{}\n{}",
        book::warpath(
            registry.current_workspace(),
            &book::p_processes::completions(&finished),
        ),
        book::p_processes::receipt_lines(&finished),
    )));
    book::p_processes::any_failed(&finished)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_task_turn_observed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    task_binding: &TaskRolloutBindingV1,
    requested_driver: Option<&str>,
) -> Result<TurnOutcome, TurnFailure> {
    let _external_reward_owner = EvalLabelScope::new();
    run_turn_steered_observed(
        club,
        registry,
        history,
        cancel,
        max_hops,
        events,
        None,
        Some(TaskCaptureContext {
            binding: task_binding,
            requested_driver,
        }),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn run_turn_steered(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
) -> Result<String, String> {
    run_turn_steered_observed(
        club, registry, history, cancel, max_hops, events, steers, None, None,
    )
    .map(|outcome| outcome.answer)
    .map_err(|failure| failure.message)
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) fn run_turn_steered_checkpointed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
    checkpoint: &dyn Fn(&[ChatMsg]) -> Result<(), String>,
) -> Result<String, String> {
    run_turn_steered_observed(
        club,
        registry,
        history,
        cancel,
        max_hops,
        events,
        steers,
        None,
        Some(checkpoint),
    )
    .map(|outcome| outcome.answer)
    .map_err(|failure| failure.message)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_turn_steered_checkpointed_observed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
    checkpoint: &dyn Fn(&[ChatMsg]) -> Result<(), String>,
) -> Result<TurnOutcome, TurnFailure> {
    run_turn_steered_observed(
        club,
        registry,
        history,
        cancel,
        max_hops,
        events,
        steers,
        None,
        Some(checkpoint),
    )
}

type HistoryCheckpoint<'a> = &'a dyn Fn(&[ChatMsg]) -> Result<(), String>;

#[allow(clippy::too_many_arguments)]
fn run_turn_steered_observed(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
    task_capture: Option<TaskCaptureContext<'_>>,
    history_checkpoint: Option<HistoryCheckpoint<'_>>,
) -> Result<TurnOutcome, TurnFailure> {
    let catalog = book::catalog::bind_turn(history).map_err(|message| {
        TurnFailure::new(
            format!("book generation: {message}"),
            TurnStopReason::ProviderError,
            0,
        )
    })?;
    let catalog = super::core_catalog::bind_book(catalog);
    let _book_owner = book::catalog::publish_owner(cancel as *const AtomicBool as usize, &catalog);
    let _book_catalog = book::catalog::enter(catalog);
    let _phase = crate::agent::turn::phase::Scope::enter();
    crate::agent::turn::phase::mark("harness_start");
    let effective_cancel = AtomicBool::new(cancel.load(Ordering::Acquire));
    let _owner_link = super::exec::link_child_owner(&effective_cancel, cancel);
    let done = AtomicBool::new(false);
    let timed_out = AtomicBool::new(false);
    let idle = crate::agent::turn::configured_turn_idle_timeout_secs().map(Duration::from_secs);
    let owner = &effective_cancel as *const _ as usize;
    let (relay_tx, relay_rx) = mpsc::channel();
    let result = std::thread::scope(|scope| {
        let (effective_cancel, done, timed_out) = (&effective_cancel, &done, &timed_out);
        let watcher = scope.spawn(move || {
            let mut last_progress = Instant::now();
            let mut tools = ToolsInFlight::default();
            while !done.load(Ordering::Acquire) {
                match relay_rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(event) => {
                        tools.note(&event);
                        last_progress = Instant::now();
                        let _ = events.send(event);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if super::exec::owned_child_active(owner)
                    || super::exec::owned_child_setting_up(owner)
                {
                    last_progress = Instant::now();
                }
                if !effective_cancel.load(Ordering::Acquire)
                    && idle.is_some_and(|limit| {
                        let grace = if tools.any()
                            && super::exec::tool_idle_timeout()
                                .is_some_and(|tool_limit| tool_limit <= limit)
                        {
                            Duration::from_secs(3)
                        } else {
                            Duration::ZERO
                        };
                        last_progress.elapsed() >= limit.saturating_add(grace)
                    })
                {
                    timed_out.store(true, Ordering::Release);
                    effective_cancel.store(true, Ordering::Release);
                }
                if cancel.load(Ordering::Acquire) {
                    effective_cancel.store(true, Ordering::Release);
                }
                if effective_cancel.load(Ordering::Acquire) {
                    crate::agent::tools::proc::stop_owned_for(
                        owner,
                        if timed_out.load(Ordering::Acquire) {
                            "tool_idle"
                        } else {
                            "cancelled"
                        },
                    );
                }
            }
            for event in relay_rx.try_iter() {
                let _ = events.send(event);
            }
        });
        struct Finish<'a>(&'a AtomicBool, usize);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
                if std::thread::panicking() {
                    crate::agent::tools::proc::stop_owned(self.1);
                }
            }
        }
        let finish = Finish(done, owner);
        let mut result = run_turn_steered_observed_inner(
            club,
            registry,
            history,
            effective_cancel,
            max_hops,
            &relay_tx,
            steers,
            task_capture,
            history_checkpoint,
        );
        let reason = if timed_out.load(Ordering::Acquire) {
            Some("tool_idle")
        } else if cancel.load(Ordering::Acquire) {
            Some("cancelled")
        } else if matches!(&result, Ok(outcome) if outcome.stop_reason == TurnStopReason::Deadline)
            || matches!(&result, Err(failure) if failure.stop_reason == TurnStopReason::Deadline)
        {
            Some("deadline")
        } else if matches!(&result, Ok(outcome) if outcome.stop_reason == TurnStopReason::Answer) {
            None
        } else {
            Some("owner_reap")
        };
        if let Some(reason) = reason {
            crate::agent::tools::proc::stop_owned_for(owner, reason);
        }
        drop(finish);
        drop(relay_tx);
        let _ = watcher.join();
        let kills = crate::agent::tools::proc::take_owned_kills(owner);
        crate::agent::harness::trajectory::note_proc_kills(&kills);
        if kills.iter().any(|(_, kill)| kill.reason == "cancelled") {
            match &mut result {
                Ok(outcome) => outcome.retag(Retag::OperatorKill),
                Err(failure) => failure.retag(Retag::OperatorKill),
            }
        }
        if let Ok(outcome) = &mut result {
            outcome.tools = crate::agent::harness::trajectory::tool_ledger_snapshot();
        }
        if timed_out.load(Ordering::Acquire) {
            return match result {
                Ok(mut outcome) => {
                    outcome.retag(Retag::IdleTimeout);
                    outcome.answer = format!(
                        "turn idle timeout ({}s without progress)",
                        idle.unwrap().as_secs()
                    );
                    Ok(outcome)
                }
                Err(mut failure) => {
                    failure.retag(Retag::IdleTimeout);
                    failure.message = format!(
                        "turn idle timeout ({}s without progress): {}",
                        idle.unwrap().as_secs(),
                        failure.message
                    );
                    Err(failure)
                }
            };
        }
        result
    });
    if book::continuity::generation_digest(history).is_none() {
        book::continuity::mark_legacy(history);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run_turn_steered_observed_inner(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
    task_capture: Option<TaskCaptureContext<'_>>,
    history_checkpoint: Option<HistoryCheckpoint<'_>>,
) -> Result<TurnOutcome, TurnFailure> {
    let _descendant_budget = DescendantBudgetScope::enter_root();
    crate::agent::turn::phase::mark("seat_resolution");
    let Some(pro) = resolve_seat(club, registry, history, events) else {
        return run_turn_tiered(
            club,
            registry,
            history,
            cancel,
            max_hops,
            events,
            steers,
            NeedsProTier::Off,
            task_capture,
            history_checkpoint,
        );
    };
    let fast = run_turn_tiered(
        club,
        registry,
        history,
        cancel,
        max_hops,
        events,
        steers,
        NeedsProTier::Fast,
        task_capture,
        history_checkpoint,
    );
    let Ok(outcome) = &fast else { return fast };
    if outcome.stop_reason != TurnStopReason::NeedsPro {
        return fast;
    }
    let reason = outcome.answer.trim();
    let reason = if reason.is_empty() {
        "no reason given"
    } else {
        reason
    };
    let _ = events.send(TurnEvent::Notice(format!(
        "needs-pro: escalating to {} — {reason}",
        pro.label()
    )));
    run_turn_tiered(
        pro.as_ref(),
        registry,
        history,
        cancel,
        max_hops,
        events,
        steers,
        NeedsProTier::Pro,
        task_capture,
        history_checkpoint,
    )
}

fn publish_slot_telemetry(
    events: &mpsc::Sender<TurnEvent>,
    watcher: &SubmissionWatcher,
    competition: bool,
    published: &mut Option<SubmissionSlotTelemetry>,
) {
    let next = watcher.telemetry(competition);
    if published.as_ref() == Some(&next) {
        return;
    }
    let _ = events.send(TurnEvent::SubmissionSlot(next.clone()));
    *published = Some(next);
}

#[allow(clippy::too_many_arguments)]
struct RollingDigests<'a> {
    registry: &'a ToolRegistry,
    owner: bool,
    pending: Vec<super::compactor::Digesting>,
}

impl<'a> RollingDigests<'a> {
    fn enter(registry: &'a ToolRegistry, owner: bool) -> Self {
        let pending = if owner {
            std::mem::take(
                &mut *registry
                    .rolling_digests
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            )
        } else {
            Vec::new()
        };
        Self {
            registry,
            owner,
            pending,
        }
    }
}

impl Drop for RollingDigests<'_> {
    fn drop(&mut self) {
        if self.owner && !self.pending.is_empty() {
            self.registry
                .rolling_digests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .append(&mut self.pending);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_turn_tiered(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &mut Vec<ChatMsg>,
    cancel: &AtomicBool,
    max_hops: Option<usize>,
    events: &mpsc::Sender<TurnEvent>,
    steers: Option<&crate::agent::steer::SteerQueue>,
    tier: NeedsProTier,
    task_capture: Option<TaskCaptureContext<'_>>,
    history_checkpoint: Option<HistoryCheckpoint<'_>>,
) -> Result<TurnOutcome, TurnFailure> {
    let _live_model = super::run_identity::LiveModelScope::enter(None);
    let _live_turn =
        super::run_identity::LiveTurnScope::enter(super::run_identity::live_turn().or_else(|| {
            Some(format!(
                "turn:{}:{:?}",
                registry.session_id,
                std::time::SystemTime::now()
            ))
        }));
    crate::agent::hotload::pin_headless_legs(registry);
    crate::agent::turn::phase::mark("workspace_identity");
    let workspace_state_started = Instant::now();
    let _workspace_start =
        crate::agent::harness::trajectory::WorkspaceStartScope::enter(registry.current_workspace());
    if let Some(notice) = _workspace_start.partial_notice() {
        let _ = events.send(TurnEvent::Notice(notice.to_string()));
    }
    super::trajectory::note_task_startup_phase(
        "workspace_state_ms",
        workspace_state_started.elapsed().as_millis(),
    );
    crate::agent::turn::phase::mark("formation_budget");
    let _formation_budget_scope = super::formation_budget::start_turn()
        .map_err(|message| TurnFailure::new(message, TurnStopReason::ProviderError, 0))?;
    if let Some(budget) = super::formation_budget::current()
        && !club.supports_formation_budget()
    {
        budget.note_untracked_provider();
    }
    crate::knowledge::experience::note_turn_workspace(registry.current_workspace());
    let rollout_required = env_flag("ANGEL_HARNESS_ROLLOUT_REQUIRED", false);
    let mut rollout_capture_error: Option<String> = None;
    let auxiliary_scope = registry.auxiliary.enter();
    let mut consumed_recovery_context = std::collections::HashSet::new();
    if matches!(tier, NeedsProTier::Pro) {
        registry.auxiliary.utility_entered("prior_policy_turn");
    }
    crate::agent::turn::phase::mark("rollout_start");
    let mut rollout_recorder = match RolloutRecorder::from_env(
        registry.current_workspace(),
        || {
            let mut route = club.route_identity();
            if let Some(driver) = task_capture.and_then(|capture| capture.requested_driver) {
                route.driver = driver.to_string();
            }
            route
        },
        task_capture.map(|capture| capture.binding),
    ) {
        Ok(recorder) => recorder,
        Err(error) => {
            if rollout_required {
                return Err(TurnFailure::new(
                    format!("required rollout capture could not start: {error}"),
                    TurnStopReason::CaptureFailure,
                    0,
                ));
            }
            let _ = events.send(TurnEvent::RolloutCaptureError(format!(
                "rollout capture unavailable; turn continues without it: {error}"
            )));
            RolloutRecorder::off()
        }
    };
    if rollout_required && rollout_recorder.rollout_id().is_none() {
        return Err(TurnFailure::new(
            "required rollout capture is off; select shadow or local capture".to_string(),
            TurnStopReason::CaptureFailure,
            0,
        ));
    }
    crate::agent::approval::reset_turn();
    match tier {
        NeedsProTier::Off => {}
        NeedsProTier::Fast => install_contract(history, FAST_TIER_CONTRACT),
        NeedsProTier::Pro => install_contract(history, PRO_TIER_CONTRACT),
    }
    crate::agent::turn::phase::mark("model_metadata");
    let ctx_window = club.metadata().map(|m| m.context_window).filter(|&c| c > 0);
    crate::agent::turn::phase::mark("context_assembly");
    let competition_trigger = competition_mode_trigger_live(history);
    let competition = competition_trigger.is_some();
    let metered_sota = crate::agent::club::is_sota_label(club.label());
    let streak_escalate = configured_unproductive_escalate(metered_sota, competition);
    let research_turn = !competition && research::selected(history);
    let research_origin = research_turn.then(|| research::origin(history)).flatten();
    if research_turn {
        let contract = [book::s_sources::contract(research_origin.as_deref())];
        history.push(ChatMsg::harness(book::warpath(
            registry.current_workspace(),
            &contract,
        )));
    }
    let turn_budget = configured_turn_deadline_secs_for(competition);
    let task_pace = configured_task_pace(history);
    let mut sentinel = super::sentinel::Sentinel::from_env(turn_budget);
    let sentinel_artifacts = super::sentinel::configured_artifacts();
    let sentinel_liveness_cmd = super::sentinel::configured_liveness_cmd();
    let sentinel_exact_dirs = super::sentinel::configured_exact_dirs();
    let mut sentinel_gate_blocks = 0u8;
    registry.pin_live_policies();
    let prefix_cached = club.prompt_cache_capable();
    if !prefix_cached {
        registry.reset_tool_activations();
    }
    crate::agent::tools::vision::smartcell::reset_session_ledger();
    let bubble = if metered_sota
        && (registry.tool_router_changed() || !(prefix_cached && registry.has_tool_activations()))
    {
        let task = history
            .iter()
            .rev()
            .find(|message| message.role == ChatRole::User)
            .map(|message| message.content.as_ref())
            .unwrap_or_default();
        registry.seed_tool_bubble(task)
    } else {
        ToolBubbleDecision {
            source: ToolBubbleSource::Disabled,
            tools: Vec::new(),
        }
    };
    if env_flag("ANGEL_DEBUG_TOOL_BUBBLE", false) {
        let _ = events.send(TurnEvent::Notice(format!(
            "tool bubble: {} [{}]",
            bubble.source.as_str(),
            bubble.tools.join(", ")
        )));
    }
    let skill_hints = registry
        .gauge
        .pending_skill_hints
        .swap(0, Ordering::Relaxed);
    if skill_hints > 0 {
        registry.activate_skill_for_hint();
    }
    let core_catalog = super::core_catalog::current().unwrap_or_else(super::core_catalog::snapshot);
    let mut defs =
        registry.defs_for_driver_turn(ctx_window, max_hops.is_some(), competition, metered_sota);
    if research_turn {
        research::ensure_tools(&mut defs, registry);
    }
    research::describe_surface(&mut defs, research_origin.as_deref());
    registry.apply_core_catalog(&mut defs, &core_catalog);
    let leading_system_count = history
        .iter()
        .take_while(|message| message.role == ChatRole::System)
        .count();
    let system_prompt_tokens = estimate_tokens(&history[..leading_system_count]);
    let project_doc_bytes = history
        .iter()
        .take_while(|message| crate::app::bootstrap::is_pinned_preamble(message))
        .find_map(crate::app::bootstrap::project_doc_bytes)
        .unwrap_or(0);
    let tool_schema_count = defs.len();
    let tool_schema_tokens = estimate_tool_tokens(&defs);
    let code_mode_schema_tokens = defs
        .iter()
        .find(|definition| definition.name == "code_mode")
        .map(|definition| estimate_tool_tokens(std::slice::from_ref(definition)))
        .unwrap_or(0);
    let tool_schema_peak_count = std::cell::Cell::new(tool_schema_count);
    let tool_schema_peak_tokens = std::cell::Cell::new(tool_schema_tokens);
    let tool_schema_token_requests = std::cell::Cell::new(0usize);
    let discovered_tool_schema_failures = std::cell::Cell::new(0usize);
    let lsp_postcheck =
        env_flag("ANGEL_POST_EDIT_DIAGNOSTICS", true) && registry.has_tool("lsp_diagnostics");
    let mut hop: usize = 0;
    let mut last_answer_route = club.route_identity();
    let mut book_continuity = book::continuity::Continuity::new(history);
    let task = history
        .iter()
        .rev()
        .find(|message| message.role == ChatRole::User)
        .map(|message| message.content.as_ref())
        .unwrap_or_default();
    let effort_task = effort_leg::TaskHead::new(task);
    let (research_task, research_verify) = registry.rl().research_objective(task);
    let map_context = if registry.has_tool("labyrinth") {
        crate::drive::labyrinth::context(registry.current_workspace(), &research_task)
    } else {
        String::new()
    };
    let turn_start = history
        .iter()
        .rposition(|message| message.role == ChatRole::User)
        .unwrap_or(0);
    if !map_context.is_empty()
        && !history[turn_start..].iter().any(|message| {
            message
                .content
                .contains(crate::drive::labyrinth::CONTEXT_MARK)
        })
    {
        history.push(ChatMsg::harness(map_context));
    }
    let mut live_research = crate::drive::rl_ctl::research_live::LiveResearch::new(
        registry.current_workspace(),
        &research_task,
        research_verify.as_deref(),
        &registry.session_id,
        events.clone(),
    );
    let task_active = std::env::var("ANGEL_TASK_ACTIVE").is_ok_and(|value| value == "1");
    let mut loops = book::l_loops::Loops::from_env();
    let toolcall_scavenge = env_flag("ANGEL_TOOLCALL_SCAVENGE", false);
    let history_cap = env_usize("ANGEL_HISTORY_MAX_MSGS", 0);
    let context_budget = env_usize("ANGEL_CONTEXT_BUDGET_TOKENS", 0);
    let compact_keep = env_usize("ANGEL_COMPACT_KEEP_RECENT", 12).max(2);
    let compact_keep_token_target = env_usize("ANGEL_COMPACT_KEEP_RECENT_TOKENS", 20_000);
    let mut effective_budget = compaction_budget(club, context_budget);
    let rolling_rewrite_hops = if std::env::var_os("ANGEL_ROLLING_REWRITE_HOPS").is_none()
        && (club.provider_compaction_budget().is_some()
            || effective_budget == 0
            || club.prompt_cache_capable())
    {
        0
    } else {
        env_usize("ANGEL_ROLLING_REWRITE_HOPS", 12)
    };
    let mut compact_keep_tokens = if compact_keep_token_target == 0 {
        0
    } else {
        compact_keep_token_target.min(effective_budget / 2)
    };
    if std::env::var("ANGEL_DEBUG_CTX")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        let win = club
            .metadata()
            .map(|m| m.context_window)
            .filter(|&c| c > 0)
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let _ = events.send(TurnEvent::Notice(format!(
            "ctx: club={} window={win} budget={effective_budget}",
            club.label()
        )));
    }
    let cache_stable = cache_stable_mode(club);
    crate::agent::turn::phase::mark("knowledge_broker");
    refresh_knowledge_broker_with_prefix(registry, history, effective_budget, &defs, cache_stable);
    crate::agent::turn::phase::mark("auto_recall");
    maybe_auto_recall(registry, history, effective_budget, &defs, events);
    crate::agent::turn::phase::mark("hooks_load");
    let hooks = Hooks::load();
    let action_capsule_mode = mode_for(registry);
    let turn_start = std::time::Instant::now();
    let mut next_clock_checkpoint_idx = 0usize;
    let mut workspace_mutated_seen = false;
    let request_wall_secs = request_wall_secs_for(turn_budget);
    let _request_wall = (request_wall_secs > 0).then(|| {
        super::formation_budget::RequestWallScope::enter(
            turn_start + std::time::Duration::from_secs(request_wall_secs as u64),
        )
    });
    let mut timing = TaskTimingAccumulator::default();
    let _background_scope = timing.background.enter(turn_start);
    let turn_deadline = (turn_budget > 0)
        .then(|| turn_start.checked_add(Duration::from_secs(turn_budget as u64)))
        .flatten();
    let request_wall_deadline = (request_wall_secs > 0)
        .then(|| turn_start.checked_add(Duration::from_secs(request_wall_secs as u64)))
        .flatten();
    crate::agent::harness::trajectory::reset_first_action();
    crate::agent::turn::phase::mark("trajectory_reset");
    crate::agent::harness::trajectory::reset_turn_ledger(club);
    crate::agent::harness::trajectory::set_research_turn(research_turn);
    crate::agent::harness::trajectory::note_timing_origin(turn_start);
    crate::agent::harness::trajectory::note_turn_session(&registry.session_id);
    if let Some(trigger) = competition_trigger {
        let raises =
            book::k_competition::engage_for_workspace(task_pace, registry.current_workspace());
        let entry = book::advice_turn(registry.current_workspace(), &raises, false);
        history.push(ChatMsg::harness(entry));
        let policy = match task_pace {
            TaskPace::Rapid => {
                "mutate + local preflight → authorized submission with candidate identity/receipt → improve next candidate"
            }
            TaskPace::Deep => {
                "research + targeted experiments → evidence-ready candidate; submit when authorized and the local gate passes"
            }
        };
        let _ = events.send(TurnEvent::Notice(format!(
            "competition {} pace armed (trigger: {trigger}) — {policy}",
            task_pace.as_str()
        )));
    }
    let mut slot_watcher = SubmissionWatcher::new();
    let mut watch_source: Option<ConfiguredWatchSource> = None;
    match crate::agent::harness::cartridges::active()
        .map_or(Ok(None), |cartridge| cartridge.hooks().configured_watch())
    {
        Ok(Some((id, source))) => {
            slot_watcher.adopt(&id);
            watch_source = Some(ConfiguredWatchSource::Cartridge(source));
        }
        Ok(None) => {}
        Err(error) => {
            let _ = events.send(TurnEvent::Notice(error));
        }
    }
    let mut published_slot_telemetry = None;
    publish_slot_telemetry(
        events,
        &slot_watcher,
        competition,
        &mut published_slot_telemetry,
    );
    let time_to_first_mutation_ms = std::cell::Cell::new(None::<u64>);
    let time_to_green_ms = std::cell::Cell::new(None::<u64>);
    let mut errors = book::x_execution::ErrorStreak::default();
    let preturn_code_mode = registry.take_preturn_code_mode_metrics();
    let code_mode_calls = std::cell::Cell::new(preturn_code_mode.calls);
    let code_mode_recipe_calls = std::cell::Cell::new(preturn_code_mode.recipe_calls);
    let code_mode_nested_calls = std::cell::Cell::new(preturn_code_mode.nested_calls);
    let code_mode_nested_output_bytes = std::cell::Cell::new(preturn_code_mode.nested_output_bytes);
    let code_mode_policy_rejections = std::cell::Cell::new(preturn_code_mode.policy_rejections);
    let task_recon_context_bytes = preturn_code_mode.task_recon_context_bytes;
    let mut duplicate_inspection_results = 0usize;
    let mut duplicate_inspection_bytes_saved = 0u64;
    let mut cache_lock_combo_stamped = false;
    let aged_inspection_results = std::cell::Cell::new(0usize);
    let aged_inspection_bytes_saved = std::cell::Cell::new(0u64);
    let deferred_rewrite_hops = std::cell::Cell::new(0usize);
    let eager_offload_results = std::cell::Cell::new(0usize);
    let eager_offload_bytes_saved = std::cell::Cell::new(0u64);
    let post_edit_diagnostics = PostEditDiagnosticCounters {
        enabled: lsp_postcheck,
        ..PostEditDiagnosticCounters::default()
    };
    let tool_argument_shrinks = std::cell::Cell::new(0usize);
    let tool_argument_strings_shrunk = std::cell::Cell::new(0usize);
    let tool_argument_bytes_saved = std::cell::Cell::new(0u64);
    let adaptive_reasoning = env_flag("ANGEL_ADAPTIVE_REASONING", false);
    let glm_reasoning_burn = std::cell::Cell::new(0u64);
    let glm_burn_limit = super::context::env_usize("ANGEL_GLM_THINKING_BURN", 0) as u64;
    let glm_last_hop_answered = std::cell::Cell::new(false);
    let mut green_verify_achieved = false;
    let mut green_verify_nudge_emitted = false;
    let book_cues_enabled = env_flag("ANGEL_BOOK_CUES", true);
    let post_edit_review = book_cues_enabled && book::d3456_advisories::post_edit_review_enabled();
    let mut post_edit_logic_reviewed = false;
    let mut weak_verification_pending = false;
    let mut weak_verification_told = false;
    let mut mutation_thrash = book::d3456_advisories::MutationThrash::default();
    let mut peripheral_fanout = book::d3456_advisories::PeripheralFanout::default();
    let first_write_limit = if book_cues_enabled {
        book::d3456_advisories::first_write_limit()
    } else {
        0
    };
    let no_edit_guard = book_cues_enabled && book::d3456_advisories::no_edit_guard_armed();
    let mut prewrite_calls = 0usize;
    let mut first_write_attempted = false;
    let mut first_write_nudge_emitted = false;
    let final_mile_hops = if research_turn || !book_cues_enabled {
        0
    } else {
        env_usize(
            "ANGEL_FINAL_MILE_HOPS",
            if task_active {
                book::d3456_advisories::final_mile_reserve(task_pace, max_hops.is_some())
            } else {
                0
            },
        )
    };
    let mut final_mile_active = false;
    let mut last_green_run: Option<book::v_verification::GreenRun> = None;
    let end_at_green = super::task_mode::end_at_green();
    let mut autotest_green: Option<String> = None;
    let mut autotest_hop_failed: usize = usize::MAX;
    let confirm_green_runs = book::v_verification::confirm_green_extra_runs(competition);
    let confirm_green_on_chance =
        book::v_verification::confirm_green_by_chance(task_active, competition);
    let mut edited_paths: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let track_task_facts = task_active && !competition;
    let mut last_red_run: Option<book::v_verification::RedRun> = None;
    let mut red_streak = book::v_verification::RedStreak::default();
    let mut failed_checks = 0usize;
    let mut red_seen = effort_leg::RedSeen::default();
    let mut silence = silence_guard::SilenceGuard::default();
    let mut number_sweep = number_sweep::NumberSweep::default();
    let task_wall_secs = if turn_budget > 0 {
        turn_budget
    } else {
        env_usize("ANGEL_TASK_WALL_SECS", 0)
    };
    let tests_changed_at_start = if track_task_facts {
        book::v_verification::changed_test_files(registry.current_workspace()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let edit_scope = book::v_verification::task_edit_scope(registry.current_workspace());
    let mut edit_scope_noted: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut self_authored_test_basenames: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    let self_authored_verify_guard = env_flag("ANGEL_SELF_AUTHORED_VERIFY_GUARD", false);
    let mut verification_needed = false;
    let mut untested = book::v_verification::Untested::default();
    let mut cues = book::w_workflow::Cues::default();
    let mut attempted_opaque_generation = 0;
    let unverified_completion_claims = std::cell::Cell::new(0usize);
    let mut checkpoint = book::q_stop::Checkpoint::default();
    let mut comp_closeout_blocks = 0usize;
    let mut clean_ship_blocks = 0usize;
    let mut momentum = MomentumEngine::new();
    let mut loop_facts: Vec<book::Raise> = Vec::new();
    let mut watcher_announced: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut mutation_seen = false;
    let mut hooks_serial_notice_sent = false;
    let fingerprint_started = Instant::now();
    let initial_workspace_fingerprint = workspace_fingerprint(registry.current_workspace());
    super::trajectory::note_task_startup_phase(
        "workspace_fingerprint_ms",
        fingerprint_started.elapsed().as_millis(),
    );
    let mut verification_attempt_workspace_fingerprint = None;
    let mut prose_only_workspace_fingerprint = None;
    let max_overflow_recoveries = env_usize("ANGEL_CONTEXT_OVERFLOW_RECOVERIES", 1).min(2);
    let mut overflow_recoveries = 0usize;
    let mut infeasible_context_notice_sent = false;
    let session_recovery_budget = max_session_recoveries();
    let mut session_recoveries = 0usize;
    let request_overflows = std::cell::Cell::new(0usize);
    let tool_errors_by_class =
        std::cell::Cell::new(crate::knowledge::experience::ToolErrorClasses::default());
    let provider_retries = provider_retry_budget();
    let provider_retry_backoff_ms = env_usize("ANGEL_PROVIDER_RETRY_BACKOFF_MS", 500);
    let evaluate_max_hops_workspace = env_flag("ANGEL_EVALUATE_MAX_HOPS_WORKSPACE", false);
    let mut markup_replies = 0usize;
    let mut action_capsule_metrics = ActionCapsuleMetrics::default();
    crate::agent::turn::phase::mark("experience_path");
    let exp_path = crate::knowledge::experience::driver_path();
    let tok_before = club
        .token_usage()
        .map(|u| (u.total_input, u.total_output))
        .unwrap_or((0, 0));
    let mut metered_input_accounted = 0u64;
    let truncation_before = club.truncation_usage();
    let cache_before = club.cache_usage();
    let effort_gate_before = club.effort_gate_usage();
    let hop_cache_ledger = crate::agent::turn::cache_hop_ledger_enabled();
    let mut hop_breakers: Vec<&'static str> = Vec::new();
    let mut prev_activation_gen = registry.tool_activation_generation();
    let mut prev_defs_fingerprint = crate::agent::turn::defs_fingerprint(&defs);
    let mut cached_tool_schema_tokens = estimate_tool_tokens(&defs);
    let mut hist_tokens = HistoryTokenRoll::default();
    hist_tokens.recompute(history);
    let mut last_provider_input: Option<(usize, usize)> = None;
    let write_exp = |stop: &str,
                     ok: bool,
                     hop: usize,
                     mut counters: crate::knowledge::experience::TurnCounters| {
        let resolved_route = if ok {
            club.resolved_route_identity()
        } else {
            club.route_identity()
        };
        let (a_in, a_out) = club
            .token_usage()
            .map(|u| (u.total_input, u.total_output))
            .unwrap_or(tok_before);
        let tokens = if club.token_usage().is_some() {
            vec![(
                club.label().to_string(),
                a_in.saturating_sub(tok_before.0),
                a_out.saturating_sub(tok_before.1),
            )]
        } else {
            Vec::new()
        };
        let truncation_after = club.truncation_usage();
        let cache_after = club.cache_usage();
        let effort_gate_after = club.effort_gate_usage();
        let gate_moved = effort_gate_after.withheld > effort_gate_before.withheld
            || effort_gate_after.rejections > effort_gate_before.rejections;
        if gate_moved {
            let reason = effort_gate_after
                .last
                .clone()
                .unwrap_or_else(|| "reasoning effort withheld by a capability gate".into());
            let _ = events.send(TurnEvent::Notice(format!("effort gate: {reason}")));
        }
        counters.provider_truncation_retries = truncation_after
            .retries
            .saturating_sub(truncation_before.retries);
        counters.provider_truncation_episodes = truncation_after
            .episodes
            .saturating_sub(truncation_before.episodes);
        counters.provider_truncation_retained_partials = truncation_after
            .retained_partials
            .saturating_sub(truncation_before.retained_partials);
        counters.provider_truncation_recoveries = truncation_after
            .recoveries
            .saturating_sub(truncation_before.recoveries);
        counters.provider_truncation_failures = truncation_after
            .failures
            .saturating_sub(truncation_before.failures);
        counters.skill_hints = skill_hints;
        counters.code_mode_calls = code_mode_calls.get();
        counters.code_mode_nested_calls = code_mode_nested_calls.get();
        counters.code_mode_nested_output_bytes = code_mode_nested_output_bytes.get();
        counters.code_mode_policy_rejections = code_mode_policy_rejections.get();
        counters.code_mode_recipe_calls = code_mode_recipe_calls.get();
        counters.task_recon_context_bytes = task_recon_context_bytes;
        counters.code_mode_schema_tokens = code_mode_schema_tokens;
        counters.request_overflows = request_overflows.get();
        counters.cache_control_requests = cache_after
            .control_requests
            .saturating_sub(cache_before.control_requests);
        counters.cache_read_input_tokens = cache_after
            .read_input_tokens
            .saturating_sub(cache_before.read_input_tokens);
        counters.cache_write_input_tokens = cache_after
            .write_input_tokens
            .saturating_sub(cache_before.write_input_tokens);
        counters.cache_read_accounting_responses = cache_after
            .read_accounting_responses
            .saturating_sub(cache_before.read_accounting_responses);
        counters.cache_write_accounting_responses = cache_after
            .write_accounting_responses
            .saturating_sub(cache_before.write_accounting_responses);
        counters.unverified_completion_claims = unverified_completion_claims.get();
        counters.discovered_tool_schema_failures = discovered_tool_schema_failures.get();
        counters.tool_argument_shrinks = tool_argument_shrinks.get();
        counters.tool_argument_strings_shrunk = tool_argument_strings_shrunk.get();
        counters.tool_argument_bytes_saved = tool_argument_bytes_saved.get();
        counters.aged_inspection_results = aged_inspection_results.get();
        counters.aged_inspection_bytes_saved = aged_inspection_bytes_saved.get();
        counters.eager_offload_results = eager_offload_results.get();
        counters.eager_offload_bytes_saved = eager_offload_bytes_saved.get();
        counters.post_edit_diagnostic_attempts = post_edit_diagnostics.attempts.get();
        counters.post_edit_diagnostic_findings = post_edit_diagnostics.findings.get();
        counters.post_edit_diagnostic_failures = post_edit_diagnostics.failures.get();
        counters.post_edit_diagnostic_paths_skipped = post_edit_diagnostics.paths_skipped.get();
        counters.post_edit_diagnostic_output_bytes = post_edit_diagnostics.output_bytes.get();
        counters.post_edit_diagnostic_elapsed_ms = post_edit_diagnostics.elapsed_ms.get();
        counters.tool_errors_by_class = tool_errors_by_class.get();
        crate::agent::turn::phase::mark("experience_record");
        crate::knowledge::experience::record_turn(
            &crate::knowledge::experience::TurnExperience {
                path: &exp_path,
                driver: &resolved_route.driver,
                model: resolved_route.model.as_deref(),
                reasoning_effort: resolved_route.reasoning_effort.as_deref(),
                ok,
                stop,
                latency_ms: turn_start.elapsed().as_millis(),
                hops: hop,
                time_to_first_mutation_ms: time_to_first_mutation_ms.get(),
                time_to_green_ms: time_to_green_ms.get(),
                system_prompt_tokens,
                project_doc_bytes,
                tool_schema_count,
                tool_schema_tokens,
                tool_schema_peak_count: tool_schema_peak_count.get(),
                tool_schema_peak_tokens: tool_schema_peak_tokens.get(),
                tool_schema_token_requests: tool_schema_token_requests.get(),
                counters,
                tokens,
                failovers: crate::knowledge::experience::drain_failovers(),
            },
            registry.current_workspace(),
        );
    };
    let mut verdicts = crate::knowledge::cut::TurnVerdicts::default();
    let mut post_write_verification = crate::knowledge::cut::PostWriteVerification::default();
    let mut accept_baseline_ms = 0;
    let mut accept_post_checks = 0;
    let mut accept_post_ms = 0;
    let mut accept_baseline_result = None;
    let mut accept_last_post_result = None;
    let mut accept_last_checked_workspace = None;
    let mut accept_last_summary = None;
    let task_accept_requested = std::env::var("ANGEL_TASK_ACCEPT_CMD")
        .ok()
        .filter(|command| {
            !registry.external_evaluator_only
                && crate::agent::harness::lane::subcall_depth() == 0
                && !command.trim().is_empty()
        });
    let task_accept_cmd = task_accept_requested.clone().and_then(|command| {
        let workspace_before_baseline = workspace_evidence_sha256(registry.current_workspace());
        let baseline =
            book::v_verification::run_task_accept(&command, registry.current_workspace());
        accept_baseline_ms = baseline.elapsed_ms;
        accept_baseline_result = Some(baseline.result_class);
        let workspace_after_baseline = workspace_evidence_sha256(registry.current_workspace());
        accept_last_checked_workspace = match (workspace_before_baseline, workspace_after_baseline)
        {
            (Some(before), Some(after)) if before == after => Some(after),
            _ => None,
        };
        accept_last_summary = Some(baseline.summary.clone());
        if baseline.passed {
            let _ = events.send(TurnEvent::Notice(
                "task acceptance command was already green; deterministic auto-completion disabled"
                    .to_string(),
            ));
            None
        } else {
            Some(command)
        }
    });
    macro_rules! record_rollout_error {
        ($stage:expr_2021, $error:expr_2021) => {{
            let detail = format!("{}: {}", $stage, $error);
            if rollout_capture_error.is_none() {
                rollout_capture_error = Some(detail.clone());
            }
            let _ = events.send(TurnEvent::RolloutCaptureError(if rollout_required {
                format!("required rollout capture degraded: {detail}")
            } else {
                format!("rollout capture degraded; turn outcome is unchanged: {detail}")
            }));
        }};
    }
    macro_rules! prepare_rollout_seal {
        () => {{
            let boundary_savings = aged_inspection_results.get() > 0
                || tool_argument_shrinks.get() > 0
                || duplicate_inspection_results > 0;
            if cache_stable && (deferred_rewrite_hops.get() > 0 || boundary_savings) {
                let retained_bytes: usize = history.iter().map(|m| m.content.len()).sum();
                let note = format!(
                    "cache-stable: held rewrites for the last {} hop(s); prefix retained {} content bytes; at boundaries aged {} result(s) (−{} bytes), shrank {} tool-call argument(s) (−{} bytes), and deduped {} duplicate result(s) (−{} bytes)",
                    deferred_rewrite_hops.get(), retained_bytes,
                    aged_inspection_results.get(), aged_inspection_bytes_saved.get(),
                    tool_argument_shrinks.get(), tool_argument_bytes_saved.get(),
                    duplicate_inspection_results, duplicate_inspection_bytes_saved,
                );
                let _ = events.send(TurnEvent::Notice(note));
            }
            if eval_owns_label()
                && (task_accept_requested.is_none() || accept_last_post_result == Some("passed"))
                && let Err(error) = rollout_recorder.attach_task_reward()
            {
                record_rollout_error!("task reward evidence", error);
            }
            if let Err(error) = rollout_recorder.attach_cut_reward(
                verdicts.reward(),
                !eval_owns_label(),
            ) {
                record_rollout_error!("reward evidence", error);
            }
            if let Err(error) = rollout_recorder.attach_compatibility_snapshot(|| {
                (
                    club.label().to_string(),
                    root_trajectory_json(history),
                    harness_treatment_json(),
                )
            }) {
                record_rollout_error!("compatibility snapshot", error);
            }
        }};
    }
    macro_rules! observed_outcome {
        ($outcome:expr_2021, $source:expr_2021) => {{
            let mut outcome = $outcome;
            if outcome.stop_reason == TurnStopReason::Answer {
                let notes = with_turn_deadline_cancel(cancel, turn_deadline, |verify_cancel| {
                    finish_post_write_verification(
                        registry,
                        club,
                        outcome.hops,
                        &mut post_write_verification,
                        &mut verdicts,
                        &mut rollout_recorder,
                        verify_cancel,
                    )
                });
                for note in notes {
                    let _ = events.send(TurnEvent::Notice(note.clone()));
                    outcome.answer.push_str(&format!("\n\n{note}"));
                }
            }
            if let Some(note) = verdicts.pending_note() {
                outcome.answer.push_str(&format!("\n\n{note}"));
            }
            crate::agent::harness::trajectory::note_task_answer();
            outcome.acceptance = task_acceptance_snapshot(
                task_accept_requested.as_deref(),
                task_accept_cmd.is_some(),
                accept_baseline_result,
                accept_baseline_ms,
                accept_post_checks,
                accept_post_ms,
                accept_last_post_result,
                $source,
                accept_last_checked_workspace.clone(),
                || {
                    crate::agent::harness::workspace_state::workspace_evidence_sha256(
                        registry.current_workspace(),
                    )
                },
            );
            prepare_rollout_seal!();
            if let Err(error) =
                rollout_recorder.record_auxiliary_coverage(auxiliary_scope.snapshot())
            {
                record_rollout_error!("auxiliary coverage", error);
            }
            if let Err(error) = rollout_recorder.finish_turn(
                outcome.stop_reason.as_str(),
                outcome.interrupted,
                outcome.deadline_reached,
                outcome.max_hops_reached,
                Some(outcome.answer.as_str()),
            ) {
                record_rollout_error!("terminal seal", error);
            }
            outcome.reward_binding = rollout_recorder.reward_binding();
            outcome.rollout_id = rollout_recorder.rollout_id().map(str::to_string);
            outcome.timing =
                Some(timing.finish_with_history(turn_start.elapsed().as_millis(), history));
            outcome.tools = crate::agent::harness::trajectory::tool_ledger_snapshot();
            if rollout_required {
                if let Some(error) = rollout_capture_error.take() {
                    return Err(TurnFailure {
                        acceptance: outcome.acceptance.map(Box::new),
                        rollout_id: outcome.rollout_id,
                        ..TurnFailure::new(
                            format!("required rollout capture failed: {error}"),
                            TurnStopReason::CaptureFailure,
                            outcome.hops,
                        )
                    });
                }
            }
            return Ok(outcome);
        }};
    }
    macro_rules! observed_failure {
        ($failure:expr_2021, $source:expr_2021) => {{
            let mut failure = $failure;
            if let Some(note) = verdicts.pending_note() {
                failure.message.push_str(&format!("\n\n{note}"));
            }
            failure.acceptance = task_acceptance_snapshot(
                task_accept_requested.as_deref(),
                task_accept_cmd.is_some(),
                accept_baseline_result,
                accept_baseline_ms,
                accept_post_checks,
                accept_post_ms,
                accept_last_post_result,
                $source,
                accept_last_checked_workspace.clone(),
                || {
                    crate::agent::harness::workspace_state::workspace_evidence_sha256(
                        registry.current_workspace(),
                    )
                },
            )
            .map(Box::new);
            prepare_rollout_seal!();
            if let Err(error) =
                rollout_recorder.record_auxiliary_coverage(auxiliary_scope.snapshot())
            {
                record_rollout_error!("auxiliary coverage", error);
            }
            if let Err(error) = rollout_recorder.finish_turn(
                failure.stop_reason.as_str(),
                failure.interrupted,
                failure.deadline_reached,
                failure.max_hops_reached,
                Some(failure.message.as_str()),
            ) {
                record_rollout_error!("terminal seal", error);
            }
            failure.rollout_id = rollout_recorder.rollout_id().map(str::to_string);
            if rollout_required {
                if let Some(error) = rollout_capture_error.take() {
                    failure.message = format!("required rollout capture failed: {error}");
                    failure.restamp(TurnStopReason::CaptureFailure);
                }
            }
            return Err(failure);
        }};
    }
    let unproductive_redirect = if task_active && !competition {
        UNPRODUCTIVE_REDIRECT_HOPS
    } else {
        0
    };
    macro_rules! handle_unproductive_streak {
        () => {{
            let (notice, redirect) = crate::agent::harness::trajectory::unproductive_escalation(
                hop,
                streak_escalate,
                unproductive_redirect,
            );
            if let Some(turn) = redirect.clone().or_else(|| notice.clone()) {
                history.push(ChatMsg::harness(format!(
                    "{}{turn}",
                    book::l_loops::WARNING
                )));
                let _ = events.send(TurnEvent::Notice(turn));
            }
        }};
    }
    let mut rolling_digests = RollingDigests::enter(registry, max_hops.is_none());
    'turn: loop {
        if cancel.load(Ordering::Relaxed) {
            let note = format!(
                "⛔ interrupted after {hop} hop(s) — conversation kept; \
                 send another message to steer or resume."
            );
            crate::agent::harness::trajectory::note_task_timing(
                &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
            );
            crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::Interrupt);
            log_trajectory(club, history, &note, hop, true, None);
            write_exp(
                "interrupt",
                false,
                hop,
                turn_counters!(
                    markup_replies,
                    loops.spin(),
                    errors.streak(),
                    duplicate_inspection_results,
                    duplicate_inspection_bytes_saved,
                    action_capsule_metrics,
                ),
            );
            observed_outcome!(
                TurnOutcome::stopped(note, TurnStopReason::Interrupt, hop),
                "interrupt"
            );
        }
        handle_unproductive_streak!();
        if budget_expired(turn_start.elapsed().as_secs(), turn_budget) {
            let deadline_source = if std::env::var_os("ANGEL_TURN_DEADLINE_SECS").is_some() {
                "ANGEL_TURN_DEADLINE_SECS"
            } else {
                "ANGEL_COMPETITION_TURN_DEADLINE_SECS"
            };
            let note = format!(
                "⏱ turn hit the {turn_budget}s wall-clock budget (operator cap {deadline_source}={turn_budget}) \
                 after {hop} hop(s) — stopping; conversation kept. Send another message to \
                 continue."
            );
            crate::agent::harness::trajectory::note_task_timing(
                &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
            );
            crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::Deadline);
            log_trajectory(club, history, &note, hop, true, verdicts.reward());
            write_exp(
                "deadline",
                false,
                hop,
                turn_counters!(
                    markup_replies,
                    loops.spin(),
                    errors.streak(),
                    duplicate_inspection_results,
                    duplicate_inspection_bytes_saved,
                    action_capsule_metrics,
                ),
            );
            observed_outcome!(
                TurnOutcome::stopped(
                    if research_turn {
                        research::draft(history).unwrap_or_else(|| note.clone())
                    } else {
                        note.clone()
                    },
                    TurnStopReason::Deadline,
                    hop
                )
                .with_stop_notice(note),
                "deadline"
            );
        }
        if let Some(max) = max_hops
            && hop >= max
        {
            let message = format!(
                "tool loop hit the {max}-hop runaway guard without answering \
                     (remove the positive ANGEL_MAX_HOPS override or set ANGEL_MAX_HOPS=0 for unbounded)"
            );
            crate::agent::harness::trajectory::note_task_timing(
                &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
            );
            crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::MaxHops);
            log_trajectory(club, history, &message, hop, true, verdicts.reward());
            write_exp(
                "max_hops",
                false,
                hop,
                turn_counters!(
                    markup_replies,
                    loops.spin(),
                    errors.streak(),
                    duplicate_inspection_results,
                    duplicate_inspection_bytes_saved,
                    action_capsule_metrics,
                ),
            );
            if research_turn {
                let answer =
                    research::draft(history).unwrap_or_else(|| book::q_stop::NO_DRAFT.to_string());
                observed_outcome!(
                    TurnOutcome::stopped(answer, TurnStopReason::MaxHops, hop)
                        .with_stop_notice(message),
                    "max_hops"
                );
            }
            if evaluate_max_hops_workspace {
                observed_outcome!(
                    TurnOutcome::stopped(message, TurnStopReason::MaxHops, hop),
                    "max_hops"
                );
            }
            observed_failure!(
                TurnFailure::new(message, TurnStopReason::MaxHops, hop),
                "max_hops"
            );
        }
        hop += 1;
        crate::agent::turn::phase::mark("hop_start");
        let _phase_hop = crate::agent::turn::phase::Hop;
        let _progress_hop = crate::agent::harness::trajectory::begin_progress_hop();
        if hop == 1 {
            hop_breakers.push("turn boundary");
        }
        crate::agent::turn::phase::mark("steer_drain");
        if let Some(q) = steers {
            let queued = q.drain();
            if !queued.is_empty() {
                history.push(crate::agent::steer::context_message());
                hop_breakers.push("steer injection");
            }
            for msg in queued {
                let _ = events.send(TurnEvent::Notice(format!(
                    "steer delivered → {}",
                    crate::agent::steer::snippet(&msg.content)
                )));
                history.push(msg);
            }
        }
        if !rolling_digests.pending.is_empty() {
            let late = super::compactor::drain_late(history, &mut rolling_digests.pending);
            if late.landed > 0 {
                hop_breakers.push("treebeard digest");
                eager_offload_bytes_saved.set(
                    eager_offload_bytes_saved
                        .get()
                        .saturating_sub(late.bytes as u64),
                );
                let _ = events.send(TurnEvent::Notice(format!(
                    "treebeard: {} digest(s) landed after their receipts{}",
                    late.landed,
                    if late.rolling > 0 {
                        format!(", {} still rolling", late.rolling)
                    } else {
                        String::new()
                    }
                )));
            }
        }
        crate::agent::turn::phase::mark("hop_context");
        let activation_gen = registry.tool_activation_generation();
        if activation_gen != prev_activation_gen {
            defs = registry.defs_for_driver_turn(
                ctx_window,
                max_hops.is_some(),
                competition,
                metered_sota,
            );
            if research_turn {
                research::ensure_tools(&mut defs, registry);
            }
            research::describe_surface(&mut defs, research_origin.as_deref());
            registry.apply_core_catalog(&mut defs, &core_catalog);
            prev_activation_gen = activation_gen;
            let next_fp = crate::agent::turn::defs_fingerprint(&defs);
            if prev_defs_fingerprint != next_fp {
                hop_breakers.push("defs delta");
            }
            prev_defs_fingerprint = next_fp;
            cached_tool_schema_tokens = estimate_tool_tokens(&defs);
        }
        discovered_tool_schema_failures.set(
            discovered_tool_schema_failures
                .get()
                .saturating_add(registry.activated_schema_failures(&defs)),
        );
        tool_schema_peak_count.set(tool_schema_peak_count.get().max(defs.len()));
        tool_schema_peak_tokens.set(tool_schema_peak_tokens.get().max(cached_tool_schema_tokens));
        let argument_shrink = if cache_stable {
            ToolArgumentShrink::default()
        } else {
            maybe_shrink_tool_arguments(history)
        };
        tool_argument_shrinks.set(
            tool_argument_shrinks
                .get()
                .saturating_add(argument_shrink.calls),
        );
        tool_argument_strings_shrunk.set(
            tool_argument_strings_shrunk
                .get()
                .saturating_add(argument_shrink.strings),
        );
        tool_argument_bytes_saved.set(
            tool_argument_bytes_saved
                .get()
                .saturating_add(argument_shrink.bytes_saved),
        );
        if argument_shrink.calls > 0 {
            hop_breakers.push("tool-arg shrink");
        }
        let dedup = if cache_stable {
            InspectionDedup::default()
        } else {
            maybe_dedupe_inspection_results(history)
        };
        duplicate_inspection_results = duplicate_inspection_results.saturating_add(dedup.results);
        duplicate_inspection_bytes_saved =
            duplicate_inspection_bytes_saved.saturating_add(dedup.bytes_saved);
        if dedup.results > 0 {
            hop_breakers.push("dedup rewrite");
        }
        let aging = if cache_stable {
            deferred_rewrite_hops.set(deferred_rewrite_hops.get().saturating_add(1));
            InspectionAging::default()
        } else {
            maybe_age_tool_results(history)
        };
        aged_inspection_results.set(aged_inspection_results.get().saturating_add(aging.results));
        aged_inspection_bytes_saved.set(
            aged_inspection_bytes_saved
                .get()
                .saturating_add(aging.bytes_saved),
        );
        if aging.results > 0 {
            hop_breakers.push("result aging");
        }
        book_continuity.observe(history);
        let history_len_before_prune = history.len();
        prune_history(history, history_cap);
        if history.len() < history_len_before_prune {
            hop_breakers.push("history prune");
        }
        let bg_owner = max_hops.is_none();
        if bg_owner {
            let history_len_before_splice = history.len();
            try_splice_bg_compact(registry, history, events);
            if history.len() != history_len_before_splice {
                hop_breakers.push("compaction splice");
            }
        }
        let history_rewritten = argument_shrink.calls > 0
            || dedup.results > 0
            || aging.results > 0
            || history.len() < history_len_before_prune
            || hop_breakers
                .iter()
                .any(|b| matches!(*b, "compaction splice" | "history prune"));
        let mut hist_tok = if history_rewritten {
            clear_tail_responses_replay(history, 0);
            last_provider_input = None;
            hist_tokens.recompute(history)
        } else {
            hist_tokens.observe(history)
        };
        let prompt_tok = match last_provider_input {
            Some((reported, anchor_len)) if anchor_len <= history.len() => {
                reported.saturating_add(estimate_tokens_without_replay(&history[anchor_len..]))
            }
            _ => hist_tok.saturating_add(cached_tool_schema_tokens),
        };
        let bg_defer = crate::agent::compaction::sync_compaction_uses_model()
            && bg_owner
            && bg_compact_inflight(registry)
            && prompt_tok <= effective_budget.saturating_add(effective_budget / 10);
        if cache_stable && !bg_defer && effective_budget > 0 && prompt_tok > effective_budget {
            let aged = age_tool_results_at_boundary(history);
            aged_inspection_results.set(aged_inspection_results.get().saturating_add(aged.results));
            aged_inspection_bytes_saved.set(
                aged_inspection_bytes_saved
                    .get()
                    .saturating_add(aged.bytes_saved),
            );
            if aged.results > 0 || aged.excerpts_dropped > 0 {
                clear_tail_responses_replay(history, 0);
                hop_breakers.push("tool-aging boundary");
                last_provider_input = None;
                hist_tok = hist_tokens.recompute(history);
                deferred_rewrite_hops.set(0);
            }
        }
        let compaction_used = match last_provider_input {
            Some((reported, anchor_len)) if anchor_len <= history.len() => {
                reported.saturating_add(estimate_tokens_without_replay(&history[anchor_len..]))
            }
            _ => hist_tok.saturating_add(cached_tool_schema_tokens),
        };
        let over_budget_for_compaction = effective_budget > 0 && compaction_used > effective_budget;
        let model_compaction_requested = crate::agent::compaction::sync_compaction_uses_model();
        if !bg_defer && !over_budget_for_compaction && !model_compaction_requested {
            crate::agent::harness::compact::speak_cache_budget_lift(events);
        }
        let mut compacted_this_hop = false;
        if !bg_defer
            && (over_budget_for_compaction || model_compaction_requested)
            && maybe_compact_for_turn_with_used(
                club,
                history,
                effective_budget,
                compact_keep,
                compact_keep_tokens,
                &defs,
                registry,
                events,
                Some(compaction_used),
            )
        {
            compacted_this_hop = true;
            last_provider_input = None;
            hop_breakers.push("sync compaction");
            hist_tokens.recompute(history);
        }
        let rolling_flush = cache_stable
            && rolling_rewrite_hops > 0
            && deferred_rewrite_hops.get() >= rolling_rewrite_hops.max(4);
        let explicit_rolling_min = std::env::var_os("ANGEL_ROLLING_REWRITE_MIN_TOKENS").is_some();
        let rolling_rewrite_min_tokens = env_usize("ANGEL_ROLLING_REWRITE_MIN_TOKENS", 24_000);
        let rolling_rewrite_min_tokens = if rolling_rewrite_min_tokens > 0 && effective_budget > 0 {
            if !explicit_rolling_min && effective_budget >= 96_000 {
                // On large-window prompt-cache models (e.g. 200K–1M), premature
                // 24K rolling flushes destroy the warm cached prefix and cost
                // more than keeping the append-only tail intact.
                (effective_budget / 2).max(rolling_rewrite_min_tokens)
            } else {
                rolling_rewrite_min_tokens.min(effective_budget / 6)
            }
        } else {
            rolling_rewrite_min_tokens
        };
        let rolling_flush =
            rolling_flush && hist_tok + cached_tool_schema_tokens >= rolling_rewrite_min_tokens;
        let boundary_already_broken = hop_breakers.iter().any(|b| {
            matches!(
                *b,
                "compaction splice" | "sync compaction" | "history prune"
            )
        });
        if cache_stable && (rolling_flush || boundary_already_broken) {
            let min_saved_bytes = if boundary_already_broken || rolling_rewrite_min_tokens == 0 {
                0
            } else {
                env_usize("ANGEL_ROLLING_REWRITE_MIN_SAVED_BYTES", 16_384) as u64
            };
            let mut candidate = if min_saved_bytes > 0 {
                Some(history.clone())
            } else {
                None
            };
            let target_history = candidate.as_mut().unwrap_or(history);
            let aged = age_tool_results_at_boundary(target_history);
            let shrunk = maybe_shrink_tool_arguments(target_history);
            let deduped = maybe_dedupe_inspection_results(target_history);
            let total_saved = aged
                .bytes_saved
                .saturating_add(shrunk.bytes_saved)
                .saturating_add(deduped.bytes_saved);
            if total_saved >= min_saved_bytes {
                if let Some(updated) = candidate {
                    *history = updated;
                }
                aged_inspection_results
                    .set(aged_inspection_results.get().saturating_add(aged.results));
                aged_inspection_bytes_saved.set(
                    aged_inspection_bytes_saved
                        .get()
                        .saturating_add(aged.bytes_saved),
                );
                tool_argument_shrinks.set(tool_argument_shrinks.get().saturating_add(shrunk.calls));
                tool_argument_bytes_saved.set(
                    tool_argument_bytes_saved
                        .get()
                        .saturating_add(shrunk.bytes_saved),
                );
                duplicate_inspection_results =
                    duplicate_inspection_results.saturating_add(deduped.results);
                duplicate_inspection_bytes_saved =
                    duplicate_inspection_bytes_saved.saturating_add(deduped.bytes_saved);
                clear_tail_responses_replay(history, 0);
                last_provider_input = None;
                hist_tokens.recompute(history);
                deferred_rewrite_hops.set(0);
                if rolling_flush {
                    hop_breakers.push("rolling boundary flush");
                }
            } else {
                deferred_rewrite_hops.set(0);
            }
        }
        let context_fit = if over_budget_for_compaction && !compacted_this_hop {
            fit_tool_results_to_budget(history, effective_budget, &defs)
        } else {
            0
        };
        if context_fit > 0 {
            clear_tail_responses_replay(history, 0);
            hop_breakers.push("context-fit trim");
            last_provider_input = None;
            hist_tokens.recompute(history);
            let _ = events.send(TurnEvent::Notice(format!(
                "trimmed {context_fit} recent tool result(s) to fit the active context window"
            )));
        } else if !infeasible_context_notice_sent
            && !compacted_this_hop
            && effective_budget > 0
            && match last_provider_input {
                Some((reported, anchor_len)) if anchor_len <= history.len() => {
                    reported.saturating_add(estimate_tokens_without_replay(&history[anchor_len..]))
                }
                _ => hist_tokens
                    .observe(history)
                    .saturating_add(cached_tool_schema_tokens),
            } > effective_budget
        {
            infeasible_context_notice_sent = true;
            let _ = events.send(TurnEvent::Notice(format!(
                "context target cannot be met by trimming tool results (target {effective_budget}); protected instructions, tool schemas and fresh evidence retained; provider limits still apply"
            )));
        }
        let bg_due = bg_owner
            && crate::agent::harness::compact::bg_compact_due(compaction_used, effective_budget);
        if bg_owner && bg_defer && !bg_due {
            crate::agent::harness::compact::speak_cache_budget_lift(events);
        }
        if bg_due {
            maybe_start_bg_compact(
                history,
                effective_budget,
                compact_keep,
                compact_keep_tokens,
                &defs,
                registry,
                events,
            );
        }
        if task_capture.is_some() {
            deliver_job_completions(registry, history, events);
        }
        let hist_tok = hist_tokens.observe(history);
        let gauge_used = match last_provider_input {
            Some((reported, anchor_len)) if anchor_len <= history.len() => {
                reported.saturating_add(estimate_tokens_without_replay(&history[anchor_len..]))
            }
            _ => hist_tok.saturating_add(cached_tool_schema_tokens),
        };
        registry
            .gauge
            .used_tokens
            .store(gauge_used, Ordering::Relaxed);
        registry
            .gauge
            .budget_tokens
            .store(effective_budget, Ordering::Relaxed);
        let watch_notify = if slot_watcher.slot_id().is_some() {
            if watch_source.is_none() {
                watch_source = open_configured_status_source(registry.current_workspace());
            }
            slot_watcher.poll(watch_source.as_mut())
        } else {
            None
        };
        if let Some(error) = watch_source
            .as_mut()
            .and_then(StatusSource::take_error_notice)
        {
            let _ = events.send(TurnEvent::Notice(error));
        }
        publish_slot_telemetry(
            events,
            &slot_watcher,
            competition,
            &mut published_slot_telemetry,
        );
        if let Some(notify) = watch_notify
            && watcher_announced.insert(notify.id.clone())
        {
            let _ = events.send(TurnEvent::Notice(notify.injection_text()));
            history.push(ChatMsg::harness(book::k_competition::watcher_turn(
                registry.current_workspace(),
                &notify,
            )));
        }
        let mut provider_attempt = 0usize;
        const MAX_RESERVATION_CORRECTIONS: usize = 6;
        let mut reservation_corrections = 0usize;
        let mut last_reservation: Option<crate::agent::club::ReservationRefusal> = None;
        let mut empty_reply_noted = false;
        let output_cap_notes = std::cell::Cell::new(0usize);
        let notes_workspace = registry.current_workspace().to_path_buf();
        let mut note_failed_reply =
            |error: &str, reasoning_only: bool, history: &mut Vec<ChatMsg>| {
                let Some(route) = book::x_execution::failed_reply(error, reasoning_only) else {
                    return;
                };
                if route == book::x_execution::EMPTY {
                    if empty_reply_noted {
                        return;
                    }
                    empty_reply_noted = true;
                } else if output_cap_notes.get() < book::x_execution::OUTPUT_CAP_LIMIT {
                    output_cap_notes.set(output_cap_notes.get() + 1);
                } else {
                    return;
                }
                let note = if book_cues_enabled {
                    let mut note = book::warpath(
                        &notes_workspace,
                        &[book::Raise::new(route, error.to_string())],
                    );
                    if route != book::x_execution::EMPTY {
                        note.push_str(&format!("\n({error})"));
                    }
                    note
                } else if route == book::x_execution::EMPTY {
                    "Your previous reply was empty. Continue with a concrete tool call or response."
                        .to_string()
                } else {
                    format!(
                        "Your previous response reached the output token cap before completing ({error}). \
                         Continue concisely in smaller steps (for example, write notes or one focused file per turn)."
                    )
                };
                history.push(ChatMsg::harness(note));
            };
        crate::agent::turn::phase::mark("context_assembled");
        let red_hop = red_seen.take(failed_checks);
        let stuck_hop = silence.take_wake();
        let reply = loop {
            if let Some(line) = autotest_green.take() {
                let notice = super::task_mode::completion_notice(&line, &edited_paths);
                let _ = events.send(TurnEvent::Notice(
                    "task complete: the test run after the last edit passed in full; no closing model call".into(),
                ));
                break crate::agent::club::ClubReply::Text(notice);
            }
            if cancel.load(Ordering::Acquire)
                || budget_expired(turn_start.elapsed().as_secs(), turn_budget)
            {
                continue 'turn;
            }
            let calibration = crate::agent::club::model_defaults::pin_request();
            let before_advice = history.len();
            let handoff = if book_cues_enabled {
                book_continuity.prepare(history, &club.resolved_route_identity())
            } else {
                false
            };
            live_research.poll(registry.current_workspace(), history, handoff);
            if let Some(notice) = registry
                .rl()
                .take_research_notice(registry.current_workspace())
            {
                history.push(ChatMsg::harness(notice));
            }
            if history.len() != before_advice {
                fit_tool_results_to_budget(history, effective_budget, &defs);
                hist_tokens.recompute(history);
            }
            let hist_tok = hist_tokens.observe(history);
            crate::agent::turn::phase::mark("history_checkpoint");
            if let Some(checkpoint) = history_checkpoint
                && let Err(error) = checkpoint(history)
            {
                let message = format!(
                    "provider request not started: could not durably checkpoint input: {error}"
                );
                let _ = events.send(TurnEvent::Notice(message.clone()));
                observed_failure!(
                    TurnFailure::new(message, TurnStopReason::CheckpointFailure, hop),
                    "checkpoint_failure"
                );
            }
            tool_schema_token_requests.set(
                tool_schema_token_requests
                    .get()
                    .saturating_add(cached_tool_schema_tokens),
            );
            let mut emitted_answer = false;
            let mut emitted_reasoning = false;
            let has_friction = errors.streak() > 0 || loops.spin() >= 2;
            let adaptive_armed = adaptive_reasoning;
            let mut effective_effort = if adaptive_armed {
                adaptive_effort(club, hop.saturating_sub(1), has_friction)
            } else {
                None
            };
            if let Some(demotion) = burn_demotion(
                club,
                glm_reasoning_burn.get(),
                glm_last_hop_answered.get(),
                glm_burn_limit,
            ) {
                effective_effort = Some(demotion);
            }
            let (leg_effort, leg_source) = effort_leg::decide(
                registry,
                club,
                &effort_task,
                &effort_leg::Hop {
                    index: hop.saturating_sub(1),
                    friction: has_friction,
                    tool_errors: timing.tool_errors,
                    failed_checks,
                    red: red_hop,
                    stuck: stuck_hop,
                },
                effective_effort,
            );
            effective_effort = leg_effort;
            crate::agent::harness::trajectory::note_effort_leg(
                leg_source.as_ref().map(effort_leg::receipt),
            );
            crate::agent::turn::phase::mark("policy_identity");
            let rollout_attempt =
                match rollout_recorder.begin_policy_attempt(history, &defs, || {
                    let mut ident = club.route_identity();
                    if let Some(effort) = effective_effort.as_ref() {
                        ident.reasoning_effort = Some(effort.clone());
                    }
                    ident
                }) {
                    Ok(attempt) => attempt,
                    Err(error) => {
                        record_rollout_error!("policy request", error);
                        None
                    }
                };
            let hop_input_before = club.token_usage().map(|u| u.total_input);
            let hop_cache_before = hop_cache_ledger.then(|| {
                (
                    club.cache_usage(),
                    club.token_usage().map(|u| u.total_input).unwrap_or(0),
                )
            });
            let estimated_request_input =
                u64::try_from(hist_tok.saturating_add(cached_tool_schema_tokens))
                    .unwrap_or(u64::MAX);
            let metered_input_before = metered_sota.then(|| {
                club.token_usage()
                    .map(|usage| usage.total_input)
                    .unwrap_or(0)
            });
            auxiliary_scope.observe_recovery_context(history, &mut consumed_recovery_context);
            crate::agent::turn::phase::mark("verifier_preflight");
            super::run_identity::prepare_verifier(
                registry.current_workspace(),
                registry.external_evaluator_only,
                task_accept_cmd.as_deref(),
            );
            super::run_identity::prepare_turn(
                max_hops,
                effective_budget,
                compact_keep,
                compact_keep_tokens,
            );
            crate::agent::harness::trajectory::begin_model_request();
            let model_start_ms = turn_start.elapsed().as_millis();
            timing.call_start_ms = model_start_ms;
            timing.call_first_delta = None;
            timing.call_first_answer = None;
            timing.call_last_delta = None;
            timing.call_max_idle_ms = 0;
            let mut provider_not_started = false;
            let _ledger = book::connect::enter(registry.current_workspace());
            let retained_before = club.truncation_usage().retained_partials;
            let result =
                with_turn_deadline_cancel(cancel, request_wall_deadline, |effective_cancel| {
                    crate::agent::turn::phase::mark("bind_run_identity");
                    club.bind_run_identity(effective_effort.as_deref())?;
                    if effective_cancel.load(Ordering::Acquire)
                        || turn_deadline.is_some_and(|deadline| {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            remaining.is_zero()
                        })
                    {
                        provider_not_started = true;
                        return Err("provider request not started: turn deadline reached".into());
                    }
                    crate::agent::club::set_pending_responses_replay(None);
                    crate::agent::turn::phase::mark("request_sent");
                    warm_beside_first_request();
                    match effective_effort.as_deref() {
                        Some(effort) => club.chat_streaming_with_effort(
                            history,
                            &defs,
                            Some(effort),
                            effective_cancel,
                            &mut |delta| match delta {
                                crate::agent::club::StreamDelta::Content(t) => {
                                    if !t.is_empty() {
                                        timing.note_answer(turn_start.elapsed().as_millis());
                                    }
                                    emitted_answer = true;
                                    let _ = events.send(TurnEvent::Token(t.to_string()));
                                }
                                crate::agent::club::StreamDelta::Reasoning(r) => {
                                    if !r.is_empty() {
                                        timing.note_visible(turn_start.elapsed().as_millis());
                                    }
                                    emitted_reasoning = true;
                                    let _ = events.send(TurnEvent::Reasoning(r.to_string()));
                                }
                                crate::agent::club::StreamDelta::Heartbeat => {
                                    let _ = events.send(TurnEvent::Heartbeat);
                                }
                            },
                        ),
                        None => {
                            club.chat_streaming(history, &defs, effective_cancel, &mut |delta| {
                                match delta {
                                    crate::agent::club::StreamDelta::Content(t) => {
                                        if !t.is_empty() {
                                            timing.note_answer(turn_start.elapsed().as_millis());
                                        }
                                        emitted_answer = true;
                                        let _ = events.send(TurnEvent::Token(t.to_string()));
                                    }
                                    crate::agent::club::StreamDelta::Reasoning(r) => {
                                        if !r.is_empty() {
                                            timing.note_visible(turn_start.elapsed().as_millis());
                                        }
                                        emitted_reasoning = true;
                                        let _ = events.send(TurnEvent::Reasoning(r.to_string()));
                                    }
                                    crate::agent::club::StreamDelta::Heartbeat => {
                                        let _ = events.send(TurnEvent::Heartbeat);
                                    }
                                }
                            })
                        }
                    }
                });
            crate::agent::harness::trajectory::end_model_request();
            crate::agent::turn::phase::mark("stream_done");
            let model_end_ms = turn_start.elapsed().as_millis();
            timing.note_model_wait(Duration::from_millis(
                (model_end_ms - model_start_ms) as u64,
            ));
            timing.note_model_span(model_start_ms, model_end_ms);
            crate::agent::harness::trajectory::note_task_timing(
                &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
            );
            if provider_not_started {
                let _ = rollout_recorder.fail_policy_attempt(
                    rollout_attempt,
                    "provider request not started: turn deadline reached",
                    false,
                    false,
                );
                continue 'turn;
            }
            if let Some(input_before) = metered_input_before {
                let provider_reported = club
                    .token_usage()
                    .map(|usage| usage.total_input.saturating_sub(input_before))
                    .unwrap_or(0);
                let previous = metered_input_accounted;
                metered_input_accounted = metered_input_accounted
                    .saturating_add(provider_reported.max(estimated_request_input));
                if let Some(input_tokens) = input_milestone(previous, metered_input_accounted) {
                    let _ = events.send(TurnEvent::SpendMilestone { input_tokens });
                }
            }
            let cut_off = club.truncation_usage().retained_partials > retained_before
                && output_cap_notes.get() < book::x_execution::OUTPUT_CAP_LIMIT;
            let result = result.and_then(|reply| match reply {
                crate::agent::club::ClubReply::Text(ref text)
                    if text.trim().is_empty() && !cancel.load(Ordering::Relaxed) =>
                {
                    if emitted_answer {
                        let _ = events.send(TurnEvent::SuppressPartial);
                        emitted_answer = false;
                    }
                    Err("club returned an empty reply (no text and no tool calls)".to_string())
                }
                crate::agent::club::ClubReply::Text(ref text)
                    if cut_off && !cancel.load(Ordering::Relaxed) =>
                {
                    if emitted_answer {
                        let _ = events.send(TurnEvent::SuppressPartial);
                        emitted_answer = false;
                    }
                    Err(cut_off_reason(text))
                }
                _ => Ok(reply),
            });
            match result {
                Ok(reply) => {
                    let resolved = club.resolved_route_identity();
                    super::run_identity::select_answer_route(&resolved);
                    if resolved.driver != last_answer_route.driver
                        || resolved.model != last_answer_route.model
                    {
                        crate::agent::harness::trajectory::note_route_switch(
                            hop,
                            &last_answer_route,
                            &resolved,
                        );
                        last_answer_route = resolved;
                    }
                    glm_last_hop_answered
                        .set(matches!(reply, crate::agent::club::ClubReply::Text(_)));
                    if let Some(burn) = club
                        .token_usage()
                        .map(|u| u.last_reasoning)
                        .filter(|burn| *burn > 0)
                    {
                        glm_reasoning_burn.set(glm_reasoning_burn.get().saturating_add(burn));
                    }
                    if let Err(error) =
                        rollout_recorder.complete_policy_attempt(rollout_attempt, &reply, || {
                            let mut ident = club.resolved_route_identity();
                            if let Some(effort) = effective_effort.as_ref() {
                                ident.reasoning_effort = Some(effort.clone());
                            }
                            ident
                        })
                    {
                        record_rollout_error!("policy response", error);
                    }
                    drop(calibration);
                    if let (Some(before_in), Some(usage)) = (hop_input_before, club.token_usage()) {
                        let hop_in = usage.total_input.saturating_sub(before_in);
                        if hop_in > 0 {
                            let anchored = hop_in.saturating_add(usage.last_reasoning);
                            last_provider_input = Some((
                                usize::try_from(anchored).unwrap_or(usize::MAX),
                                history.len(),
                            ));
                        }
                    }
                    if let Some((cache_snap, input_snap)) = hop_cache_before {
                        let cache_now = club.cache_usage();
                        let input_now = club
                            .token_usage()
                            .map(|u| u.total_input)
                            .unwrap_or(input_snap);
                        let sample = crate::agent::turn::HopCacheSample {
                            hop,
                            input: input_now.saturating_sub(input_snap),
                            cache_read: cache_now
                                .read_input_tokens
                                .saturating_sub(cache_snap.read_input_tokens),
                            cache_write: cache_now
                                .write_input_tokens
                                .saturating_sub(cache_snap.write_input_tokens),
                            reported: cache_now.read_accounting_responses
                                > cache_snap.read_accounting_responses,
                            breakers: std::mem::take(&mut hop_breakers),
                        };
                        if let Some(notice) =
                            crate::agent::turn::cache_ledger_fold(club.label(), sample)
                        {
                            let _ = events.send(TurnEvent::Notice(notice));
                        }
                    }
                    if budget_expired(turn_start.elapsed().as_secs(), turn_budget) {
                        if research_turn
                            && let crate::agent::club::ClubReply::Text(answer) = &reply
                            && !answer.trim().is_empty()
                            && !crate::agent::club::contains_raw_tool_markup(answer)
                        {
                            history.push(ChatMsg::assistant(research::finalize(answer)));
                        }
                        if emitted_answer || emitted_reasoning {
                            let _ = events.send(TurnEvent::SuppressPartial);
                        }
                        continue 'turn;
                    }
                    break reply;
                }
                Err(err) => {
                    let attempt_cancelled = || {
                        cancel.load(Ordering::Acquire)
                            || budget_expired(turn_start.elapsed().as_secs(), turn_budget)
                    };
                    let incomplete_stream = is_recoverable_stream_error(&err);
                    let reasoning_only_reply = emitted_reasoning && !emitted_answer;
                    if incomplete_stream && !attempt_cancelled() {
                        trajectory::note_stream_cut(hop);
                    }
                    let retry_allowed = !attempt_cancelled()
                        && retryable_provider_failure(&err, emitted_answer, incomplete_stream);
                    if let Err(capture_error) = rollout_recorder.fail_policy_attempt(
                        rollout_attempt,
                        &err,
                        emitted_answer,
                        retry_allowed,
                    ) {
                        record_rollout_error!("provider failure", capture_error);
                    }
                    drop(calibration);
                    if attempt_cancelled() {
                        if emitted_answer || emitted_reasoning {
                            let _ = events.send(TurnEvent::SuppressPartial);
                        }
                        continue 'turn;
                    }
                    let output_cap_exhausted = book::x_execution::is_output_cap_truncation(&err)
                        && output_cap_notes.get() >= book::x_execution::OUTPUT_CAP_LIMIT;
                    let failure = decide_failure(
                        registry,
                        &err,
                        &FailureContext {
                            emitted_answer,
                            output_cap_exhausted,
                            attempt: provider_attempt,
                            budget: provider_retries,
                            backoff_ms: provider_retry_backoff_ms,
                            elapsed: turn_start.elapsed(),
                        },
                    );
                    let context_overflow = failure.verdict.class == FailureClass::Context;
                    if !emitted_answer
                        && !incomplete_stream
                        && !cancel.load(Ordering::Relaxed)
                        && context_overflow
                    {
                        request_overflows.set(request_overflows.get().saturating_add(1));
                    }
                    let reservation_refused =
                        crate::agent::club::error_indicates_reservation_exceeds(&err);
                    if reservation_refused
                        && !emitted_answer
                        && !incomplete_stream
                        && !cancel.load(Ordering::Relaxed)
                    {
                        let refusal = crate::agent::club::reservation_refusal(&err);
                        let shrinking = match (&refusal, &last_reservation) {
                            (Some(now), Some(earlier)) => now.smaller_than(earlier),
                            _ => true,
                        };
                        if shrinking && reservation_corrections < MAX_RESERVATION_CORRECTIONS {
                            let before = context_tokens(history, &defs);
                            let target = refusal
                                .as_ref()
                                .map_or(before / 2, |refusal| refusal.context_budget(before))
                                .max(256);
                            let mut after = before;
                            if target < before {
                                compact_for_reservation_local(
                                    history,
                                    target,
                                    compact_keep,
                                    compact_keep_token_target.min(target / 2),
                                    &defs,
                                    registry,
                                    events,
                                );
                                after = context_tokens(history, &defs);
                                if after < before {
                                    if effective_budget > 0 {
                                        effective_budget = effective_budget.min(target);
                                        compact_keep_tokens = if compact_keep_token_target == 0 {
                                            0
                                        } else {
                                            compact_keep_token_target.min(effective_budget / 2)
                                        };
                                    }
                                    hop_breakers.push("reservation compaction");
                                }
                            }
                            if after < before
                                || crate::agent::club::error_notes_lower_output_limit(&err)
                            {
                                reservation_corrections += 1;
                                if emitted_reasoning {
                                    let _ = events.send(TurnEvent::SuppressPartial);
                                }
                                let amounts =
                                    refusal.as_ref().map_or_else(String::new, |refusal| {
                                        format!(
                                            " ({:.4} needed held, {:.4} available)",
                                            refusal.required, refusal.available
                                        )
                                    });
                                let _ = events.send(TurnEvent::Notice(format!(
                                    "the gateway would not hold credit for this request{amounts}; made the request smaller before asking again (conversation {before} → {after} estimated tokens, correction {reservation_corrections}/{MAX_RESERVATION_CORRECTIONS})"
                                )));
                                last_reservation = refusal;
                                continue;
                            }
                        }
                    }
                    if !emitted_answer
                        && !incomplete_stream
                        && !cancel.load(Ordering::Relaxed)
                        && context_overflow
                        && !reservation_refused
                        && overflow_recoveries < max_overflow_recoveries
                        && effective_budget > 0
                    {
                        let before = context_tokens(history, &defs);
                        let recovery_budget =
                            effective_budget.min(before.saturating_mul(3) / 4).max(256);
                        let compacted = maybe_compact_for_turn(
                            club,
                            history,
                            recovery_budget,
                            compact_keep,
                            compact_keep_token_target.min(recovery_budget / 2),
                            &defs,
                            registry,
                            events,
                        );
                        let fitted = fit_tool_results_to_budget(history, recovery_budget, &defs);
                        let after = context_tokens(history, &defs);
                        if (compacted || fitted > 0) && after < before {
                            effective_budget = effective_budget.min(recovery_budget);
                            compact_keep_tokens = if compact_keep_token_target == 0 {
                                0
                            } else {
                                compact_keep_token_target.min(effective_budget / 2)
                            };
                            last_provider_input = None;
                            hop_breakers.push("overflow compaction");
                            overflow_recoveries += 1;
                            if emitted_reasoning {
                                let _ = events.send(TurnEvent::SuppressPartial);
                            }
                            let _ = events.send(TurnEvent::Notice(format!(
                                "provider rejected an oversized context; compacted and rebuilt the request ({before} → {after} estimated tokens, active budget {effective_budget}, recovery {overflow_recoveries}/{max_overflow_recoveries})"
                            )));
                            continue;
                        }
                    }
                    let mut stop_after_session_recovery = false;
                    if !emitted_answer
                        && !incomplete_stream
                        && !cancel.load(Ordering::Relaxed)
                        && session_recoveries < session_recovery_budget
                        && !is_permanent_provider_error(&err)
                        && !reservation_refused
                        && let Some((fault, note)) = recover_session(
                            club,
                            registry,
                            history,
                            &err,
                            hop,
                            effective_budget,
                            compact_keep,
                            compact_keep_tokens,
                            &defs,
                            events,
                            cancel,
                        )
                    {
                        session_recoveries += 1;
                        hop_breakers.push("teacher-watch");
                        if emitted_reasoning {
                            let _ = events.send(TurnEvent::SuppressPartial);
                        }
                        history.push(ChatMsg::harness(book::warpath(
                            registry.current_workspace(),
                            &[book::Raise::new(book::x_execution::SESSION, note.clone())],
                        )));
                        let _ = events.send(TurnEvent::Notice(note.clone()));
                        if fault.retries_same_club()
                            && retry_budget_allows(provider_retries, provider_attempt)
                        {
                            provider_attempt = provider_attempt.saturating_add(1);
                            note_failed_reply(&err, reasoning_only_reply, history);
                            continue;
                        }
                        stop_after_session_recovery = true;
                    }
                    if !cancel.load(Ordering::Relaxed)
                        && !stop_after_session_recovery
                        && failure.verdict.retry
                    {
                        provider_attempt = provider_attempt.saturating_add(1);
                        if emitted_reasoning || emitted_answer {
                            let _ = events.send(TurnEvent::SuppressPartial);
                        }
                        note_failed_reply(&err, reasoning_only_reply, history);
                        let failure_stage = if incomplete_stream {
                            "provider stream incomplete"
                        } else {
                            "provider call failed before output"
                        };
                        let retry_plan = match provider_retries {
                            Some(limit) => format!("retrying {provider_attempt}/{limit}"),
                            None => format!(
                                "retrying attempt {provider_attempt} \
                                 (ANGEL_PROVIDER_RETRIES unset: unbounded)"
                            ),
                        };
                        let _ = events.send(TurnEvent::Notice(format!(
                            "{failure_stage}; {retry_plan}: {err}{}",
                            leg_note(&failure.leg)
                        )));
                        let backoff_started = Instant::now();
                        let backoff = Duration::from_millis(u64::from(failure.verdict.delay_ms));
                        let slice = Duration::from_millis(50);
                        let mut waited = Duration::ZERO;
                        while waited < backoff && !cancel.load(Ordering::Relaxed) {
                            std::thread::sleep(slice.min(backoff - waited));
                            waited += slice;
                        }
                        timing.note_model_retry_wait(backoff_started.elapsed());
                        if cancel.load(Ordering::Relaxed) {
                            continue 'turn;
                        }
                        continue;
                    }
                    let (leg_source, leg_digest) = leg_parts(&failure.leg);
                    crate::agent::harness::trajectory::note_provider_unavailable(
                        hop,
                        failure.verdict.class.as_str(),
                        leg_source,
                        leg_digest,
                    );
                    let stop_reason = if crate::agent::club::error_indicates_refusal(&err) {
                        TurnStopReason::Declined
                    } else {
                        TurnStopReason::ProviderError
                    };
                    crate::agent::harness::trajectory::note_stop_reason(stop_reason);
                    log_trajectory(club, history, "", hop, false, None);
                    eprintln!(
                        "[turn] {} provider call failed on hop {hop} after {} retry attempt(s): {err}{}",
                        club.label(),
                        provider_attempt,
                        leg_note(&failure.leg)
                    );
                    write_exp(
                        "provider_error",
                        false,
                        hop,
                        turn_counters!(
                            markup_replies,
                            loops.spin(),
                            errors.streak(),
                            duplicate_inspection_results,
                            duplicate_inspection_bytes_saved,
                            action_capsule_metrics,
                        ),
                    );
                    let retry_disposition = if stop_after_session_recovery {
                        "not retried: the long-session recovery latch owned this fault".to_string()
                    } else if reservation_refused {
                        format!(
                            "not sent again: the gateway will not hold credit for this request \
                             and it could not be made smaller ({reservation_corrections} \
                             correction(s) tried)"
                        )
                    } else if is_permanent_provider_error(&err) {
                        "not retried: permanent provider error (authentication, configuration, \
                         or exhausted quota)"
                            .to_string()
                    } else if !retry_allowed {
                        "not retried: visible text was already streamed for this hop".to_string()
                    } else if output_cap_exhausted {
                        format!(
                            "not retried: {} replies in a row were cut off at \
                             the output cap after being told so; a re-send would repeat it",
                            book::x_execution::OUTPUT_CAP_LIMIT
                        )
                    } else if failure.declined {
                        format!(
                            "not retried: the errors leg stopped this {} failure",
                            failure.verdict.class.as_str()
                        )
                    } else {
                        match provider_retries {
                            Some(limit) => format!(
                                "provider retry limit ANGEL_PROVIDER_RETRIES={limit} exhausted"
                            ),
                            None => "provider retries are unbounded when ANGEL_PROVIDER_RETRIES \
                                     is unset"
                                .to_string(),
                        }
                    };
                    observed_failure!(
                        TurnFailure::new(
                            format!("{err}; {retry_disposition}{}", leg_note(&failure.leg)),
                            stop_reason,
                            hop,
                        ),
                        "provider_error"
                    );
                }
            }
        };
        let _reply_model =
            super::run_identity::LiveModelScope::enter(club.resolved_route_identity().model);
        let reply = match reply {
            crate::agent::club::ClubReply::Text(answer)
                if toolcall_scavenge && !defs.is_empty() =>
            {
                let recovered = crate::agent::club::scavenge_stranded_tool_calls(&answer, &defs);
                if recovered.is_empty() {
                    crate::agent::club::ClubReply::Text(answer)
                } else {
                    let names = recovered
                        .iter()
                        .map(|call| call.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let _ = events.send(TurnEvent::SuppressPartial);
                    let _ = events.send(TurnEvent::Notice(format!(
                        "scavenge: recovered {names} call{} from prose",
                        if recovered.len() == 1 { "" } else { "s" }
                    )));
                    crate::agent::club::ClubReply::Calls(recovered)
                }
            }
            reply => reply,
        };
        match reply {
            crate::agent::club::ClubReply::Text(answer) => {
                let answer_reasoning = crate::agent::club::take_pending_tool_reasoning();
                let answer = match read_self_report(&answer, tier) {
                    SelfReport::None => answer,
                    SelfReport::Escalate(reason) => {
                        let _ = events.send(TurnEvent::SuppressPartial);
                        write_exp(
                            "needs_pro",
                            false,
                            hop,
                            turn_counters!(
                                markup_replies,
                                loops.spin(),
                                errors.streak(),
                                duplicate_inspection_results,
                                duplicate_inspection_bytes_saved,
                                action_capsule_metrics,
                            ),
                        );
                        observed_outcome!(
                            TurnOutcome::stopped(
                                reason.unwrap_or_default(),
                                TurnStopReason::NeedsPro,
                                hop
                            ),
                            "needs_pro"
                        );
                    }
                    SelfReport::Ignored(rest) => {
                        let _ = events.send(TurnEvent::SuppressPartial);
                        let _ = events.send(TurnEvent::Notice(format!(
                            "needs-pro: already on {}, marker ignored",
                            club.label()
                        )));
                        rest
                    }
                };
                let mut stop_facts: Vec<book::Raise> = Vec::new();
                let mut add_fact = |raise: book::Raise| {
                    if raise.available() && !stop_facts.iter().any(|seen| seen.route == raise.route)
                    {
                        stop_facts.push(raise);
                    }
                };
                let final_check_notes =
                    with_turn_deadline_cancel(cancel, turn_deadline, |verify_cancel| {
                        finish_post_write_verification(
                            registry,
                            club,
                            hop,
                            &mut post_write_verification,
                            &mut verdicts,
                            &mut rollout_recorder,
                            verify_cancel,
                        )
                    });
                if !final_check_notes.is_empty() {
                    add_fact(book::Raise::new(
                        book::v_verification::POST_WRITE,
                        final_check_notes.join("\n\n"),
                    ));
                }
                if task_capture.is_some() && deliver_job_completions(registry, history, events) {
                    add_fact(book::Raise::new(book::p_processes::FAILED, None));
                }
                let proc_owner = cancel as *const AtomicBool as usize;
                let proc_workspace = &registry.workspace_boundary().canonical_root;
                if task_capture.is_some()
                    && crate::agent::tools::proc::owned_work_pending(proc_owner, proc_workspace)
                {
                    add_fact(book::Raise::new(book::p_processes::LIVE, None));
                }
                if !defs.is_empty() && crate::agent::club::contains_raw_tool_markup(&answer) {
                    markup_replies += 1;
                    add_fact(book::Raise::new(book::x_execution::MARKUP, None));
                }
                let current_workspace_fingerprint =
                    workspace_fingerprint(registry.current_workspace());
                let current_acceptance_workspace = task_accept_cmd
                    .as_ref()
                    .and_then(|_| workspace_evidence_sha256(registry.current_workspace()));
                let workspace_changed_after_verification =
                    match (initial_workspace_fingerprint, current_workspace_fingerprint) {
                        (Some(initial), Some(current)) => {
                            current != initial
                                && verification_attempt_workspace_fingerprint != Some(current)
                                && prose_only_workspace_fingerprint != Some(current)
                        }
                        _ => false,
                    };
                if let Some(command) = task_accept_cmd.as_deref() {
                    let last_result = accept_last_post_result.or(accept_baseline_result);
                    let reuse_unchanged_red = current_acceptance_workspace.is_some()
                        && current_acceptance_workspace == accept_last_checked_workspace
                        && last_result.is_some_and(|result| result != "passed")
                        && accept_last_summary.is_some();
                    let (passed, fact) = if reuse_unchanged_red {
                        let route = if last_result == Some("flaky") {
                            book::v_verification::FLAKY
                        } else {
                            book::v_verification::ACCEPTANCE
                        };
                        let summary = accept_last_summary
                            .clone()
                            .unwrap_or_else(|| "task acceptance failed".into());
                        (false, Some(book::Raise::new(route, summary)))
                    } else {
                        let proof = book::v_verification::run_task_accept(
                            command,
                            registry.current_workspace(),
                        );
                        accept_post_checks = accept_post_checks.saturating_add(1);
                        accept_post_ms = accept_post_ms.saturating_add(proof.elapsed_ms);
                        accept_last_post_result = Some(proof.result_class);
                        accept_last_summary = Some(proof.summary.clone());
                        let workspace_after_gate =
                            workspace_evidence_sha256(registry.current_workspace());
                        accept_last_checked_workspace =
                            match (current_acceptance_workspace.clone(), workspace_after_gate) {
                                (Some(before), Some(after)) if before == after => Some(after),
                                _ => None,
                            };
                        (proof.passed, proof.fact())
                    };
                    if passed {
                        crate::agent::harness::trajectory::note_verified(
                            turn_start.elapsed().as_millis() as u64,
                        );
                        verification_needed = false;
                        verification_attempt_workspace_fingerprint = current_workspace_fingerprint;
                        untested.note_attempt(current_workspace_fingerprint);
                        green_verify_achieved = true;
                        let _ = events.send(TurnEvent::Notice(format!(
                            "task acceptance passed at finalization: {}",
                            accept_last_summary.as_deref().unwrap_or("")
                        )));
                    } else if let Some(fact) = fact {
                        let _ = events.send(TurnEvent::Notice(format!(
                            "task acceptance remains red at answer: {}",
                            accept_last_summary.as_deref().unwrap_or("")
                        )));
                        add_fact(fact);
                    }
                }
                let confirm_runs = if confirm_green_runs > 0 {
                    confirm_green_runs
                } else if confirm_green_on_chance
                    && last_green_run.is_some()
                    && book::v_verification::edits_depend_on_chance(
                        registry.current_workspace(),
                        &edited_paths,
                    )
                {
                    book::v_verification::CHANCE_CONFIRM_GREEN_RUNS
                } else {
                    0
                };
                if confirm_runs > 0
                    && checkpoint.shows_flaky()
                    && last_green_run.as_ref().is_some_and(|green| {
                        green.workspace.is_some()
                            && green.workspace == current_workspace_fingerprint
                    })
                {
                    let green = last_green_run.take().expect("checked above");
                    let label = book::v_verification::run_label(&green.call);
                    let runs = confirm_runs + usize::from(green.substitute);
                    match book::v_verification::confirm_green_run(
                        registry,
                        &green.call,
                        runs,
                        cancel,
                    ) {
                        Ok(runs) => {
                            let _ = events.send(TurnEvent::Notice(format!(
                                "confirmed green: re-ran {label} {runs} more time(s) on the final code"
                            )));
                        }
                        Err((run, output)) => {
                            crate::agent::harness::trajectory::note_escalation(
                                hop,
                                "confirm_green_flaky",
                            );
                            add_fact(book::Raise::new(
                                book::v_verification::FLAKY,
                                format!(
                                    "Re-run {run} of {runs} of {label} failed:\n{}",
                                    book::v_verification::tail_chars(
                                        &output,
                                        book::v_verification::RUN_TAIL_CHARS
                                    )
                                ),
                            ));
                        }
                    }
                }
                if track_task_facts
                    && task_accept_cmd.is_none()
                    && let Some(fact) = book::v_verification::tests_edited_fact(
                        registry.current_workspace(),
                        &tests_changed_at_start,
                    )
                {
                    add_fact(fact);
                }
                if track_task_facts
                    && task_accept_cmd.is_none()
                    && let Some(red) = last_red_run.as_ref().filter(|red| {
                        red.workspace.is_some() && red.workspace == current_workspace_fingerprint
                    })
                {
                    add_fact(red.fact());
                }
                let verification_outstanding = verification_needed
                    || workspace_changed_after_verification
                    || registry.mutation_targets.opaque_generation() > attempted_opaque_generation;
                if track_task_facts
                    && let Some(fact) = untested.fact(
                        initial_workspace_fingerprint,
                        current_workspace_fingerprint,
                        prose_only_workspace_fingerprint,
                    )
                {
                    add_fact(fact);
                }
                let workspace_changed =
                    match (initial_workspace_fingerprint, current_workspace_fingerprint) {
                        (Some(initial), Some(current)) => current != initial,
                        _ => false,
                    };
                if no_edit_guard && !mutation_seen && !workspace_changed && !green_verify_achieved {
                    add_fact(book::Raise::new(book::d3456_advisories::NO_EDIT, None));
                }
                for raise in &loop_facts {
                    add_fact(book::Raise::new(raise.route, None));
                }
                let left = (!research_turn)
                    .then(|| {
                        book::q_stop::task_budget_left(
                            hop,
                            max_hops,
                            turn_start.elapsed().as_secs(),
                            task_wall_secs,
                        )
                    })
                    .flatten();
                if sentinel.intervene_armed() {
                    let missing = super::sentinel::missing_artifact_paths(
                        &sentinel_artifacts,
                        registry.current_workspace(),
                    );
                    let exact_violations = super::sentinel::exact_dir_violations(
                        &sentinel_exact_dirs,
                        registry.current_workspace(),
                    );
                    let liveness = sentinel_liveness_cmd.as_deref().map(|cmd| {
                        book::v_verification::run_task_accept(cmd, registry.current_workspace())
                    });
                    let liveness_failed = liveness.as_ref().is_some_and(|proof| !proof.passed);
                    let owned_service_pending = sentinel_liveness_cmd.is_some()
                        && crate::agent::tools::proc::owned_work_pending(
                            proc_owner,
                            proc_workspace,
                        );
                    if super::sentinel::gate_should_block(
                        true,
                        missing.len(),
                        exact_violations.len(),
                        liveness_failed,
                        owned_service_pending,
                        sentinel_gate_blocks,
                        left.is_some(),
                    ) {
                        sentinel_gate_blocks += 1;
                        let mut evidence_lines: Vec<String> = Vec::new();
                        if !missing.is_empty() {
                            evidence_lines.push(format!(
                                "named deliverables still missing: {}",
                                missing
                                    .iter()
                                    .map(|p| p.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                        evidence_lines.extend(exact_violations.iter().cloned());
                        if let (Some(cmd), Some(proof)) =
                            (sentinel_liveness_cmd.as_deref(), liveness.as_ref())
                            && liveness_failed
                        {
                            evidence_lines.push(format!(
                                "server liveness check failed (`{cmd}`): {}. The verifier \
                                 runs after this process exits, so (re)start the server \
                                 detached (daemonized/setsid, not a foreground shell job) \
                                 and prove it answers before finishing.",
                                proof.summary
                            ));
                        }
                        if owned_service_pending {
                            evidence_lines.push(
                                "an Angel-owned background job (proc_run) is still running: \
                                 it stops when this process exits, before the verifier \
                                 connects. Stop it and relaunch the service with \
                                 proc_run persistent=true (detached to outlive Angel), \
                                 then prove liveness with no Angel-owned jobs running."
                                    .to_string(),
                            );
                        }
                        let evidence = evidence_lines.join("\n");
                        crate::agent::harness::trajectory::note_escalation(hop, "sentinel_gate");
                        let _ = events.send(TurnEvent::Notice(format!(
                            "sentinel gate ({sentinel_gate_blocks}/{}): answer withheld — {evidence}",
                            super::sentinel::GATE_MAX_BLOCKS
                        )));
                        let _ = events.send(TurnEvent::SuppressPartial);
                        history.push(ChatMsg::assistant_with_reasoning(answer, answer_reasoning));
                        history.push(ChatMsg::harness(book::warpath(
                            registry.current_workspace(),
                            &[book::Raise::new(book::v_verification::ACCEPTANCE, evidence)],
                        )));
                        continue;
                    }
                }
                if (competition || crate::drive::comp_mode::enabled())
                    && comp_closeout_blocks < COMP_CLOSEOUT_MAX_BLOCKS
                    && max_hops.is_none_or(|max| hop < max)
                    && !budget_expired(turn_start.elapsed().as_secs(), turn_budget)
                    && let Some(reason) = competition_closeout_block_reason(
                        &answer,
                        mutation_seen || workspace_changed,
                        verification_outstanding,
                    )
                {
                    comp_closeout_blocks += 1;
                    crate::agent::harness::trajectory::note_escalation(
                        hop,
                        "competition_closeout_gate",
                    );
                    let _ = events.send(TurnEvent::Notice(format!(
                        "competition closeout gate ({comp_closeout_blocks}/{COMP_CLOSEOUT_MAX_BLOCKS}): answer withheld — {reason}"
                    )));
                    let _ = events.send(TurnEvent::SuppressPartial);
                    history.push(ChatMsg::assistant_with_reasoning(answer, answer_reasoning));
                    history.push(ChatMsg::harness(format!(
                        "[competition-closeout-gate ({comp_closeout_blocks}/{COMP_CLOSEOUT_MAX_BLOCKS})] \
                         Answer withheld to preserve your live reasoning chain (do NOT wipe context or hand off mid-candidate): {reason}. \
                         Continue RIGHT NOW in this turn: finish the exact remaining integration/proof/code edit, run the verifier/build gate, and fire the live submit command if it wins (or revert/kill it cleanly if it loses) before ending this turn."
                    )));
                    continue;
                }
                if track_task_facts
                    && !crate::drive::comp_mode::enabled()
                    && !research_turn
                    && !checkpoint.spent()
                    && clean_ship_blocks == 0
                    && max_hops.is_some_and(|max| hop < max)
                    && !budget_expired(turn_start.elapsed().as_secs(), turn_budget)
                {
                    if !mutation_seen
                        && !workspace_changed
                        && !green_verify_achieved
                        && let Some(defer_reason) = headless_deferral_block_reason(&answer)
                    {
                        clean_ship_blocks += 1;
                        crate::agent::harness::trajectory::note_escalation(
                            hop,
                            "autonomous_task_gate",
                        );
                        let _ = events.send(TurnEvent::Notice(format!(
                            "autonomous task gate (1/1): answer withheld — {defer_reason}"
                        )));
                        let _ = events.send(TurnEvent::SuppressPartial);
                        history.push(ChatMsg::assistant_with_reasoning(answer, answer_reasoning));
                        history.push(ChatMsg::harness(format!(
                            "[autonomous-task-gate] This is a headless autonomous environment — \
                             no user is available to reply, supply inputs, or confirm steps ({defer_reason}). \
                             Solve the task end-to-end using the local tools, files, and environment already present, \
                             create/update the required deliverable(s), and verify them cleanly before answering."
                        )));
                        continue;
                    }
                    if initial_workspace_fingerprint.is_none()
                        && (mutation_seen || workspace_changed)
                        && verification_outstanding
                        && !green_verify_achieved
                        && stop_facts.is_empty()
                        && left.is_some()
                    {
                        clean_ship_blocks += 1;
                        crate::agent::harness::trajectory::note_escalation(hop, "clean_ship_gate");
                        let _ = events.send(TurnEvent::Notice(
                            "clean-ship gate (1/1): answer withheld — workspace mutated without final verification"
                                .to_string(),
                        ));
                        let _ = events.send(TurnEvent::SuppressPartial);
                        history.push(ChatMsg::assistant_with_reasoning(answer, answer_reasoning));
                        history.push(ChatMsg::harness(momentum.clean_ship_gate_message()));
                        continue;
                    }
                }
                if book_cues_enabled
                    && let Some((cells, shown)) = checkpoint.engage_with(
                        registry.current_workspace(),
                        &stop_facts,
                        left.is_some(),
                        !mutation_seen && !workspace_changed,
                    )
                {
                    crate::agent::harness::trajectory::note_hop_stamps(
                        &shown.iter().map(|raise| raise.route).collect::<Vec<_>>(),
                    );
                    crate::agent::harness::trajectory::note_escalation(hop, "stop_checkpoint");
                    let _ = events.send(TurnEvent::SuppressPartial);
                    history.push(ChatMsg::assistant_with_reasoning(answer, answer_reasoning));
                    history.push(ChatMsg::harness(book::q_stop::stop_turn(
                        &cells,
                        &shown,
                        left.as_deref(),
                    )));
                    let _ = events.send(TurnEvent::Notice(format!(
                        "stop checkpoint {cells} · {}",
                        book::names(&shown)
                    )));
                    continue;
                }
                if !stop_facts.is_empty() {
                    let _ = events.send(TurnEvent::Notice(format!(
                        "answer stands · {}",
                        book::names(&stop_facts)
                    )));
                }
                if verification_outstanding {
                    unverified_completion_claims
                        .set(unverified_completion_claims.get().saturating_add(1));
                } else if mutation_seen || workspace_changed || green_verify_achieved {
                    momentum.observe_clean_ship();
                    let _ = events.send(TurnEvent::Momentum(momentum.snapshot()));
                }
                let answer = apply_final_advisor(club, registry, history, answer);
                let answer = if research_turn {
                    let rendered = research::finalize(&answer);
                    if rendered != answer {
                        let _ = events.send(TurnEvent::SuppressPartial);
                    }
                    rendered
                } else {
                    answer
                };
                crate::agent::harness::trajectory::note_research_answer(&answer);
                crate::agent::harness::trajectory::note_task_answer();
                crate::knowledge::barrel::capture_answer(
                    club,
                    registry.current_workspace(),
                    history,
                    &answer,
                );
                history.push(ChatMsg::assistant_with_reasoning(
                    answer.clone(),
                    answer_reasoning,
                ));
                crate::agent::harness::trajectory::note_task_timing(
                    &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
                );
                if research_turn && budget_expired(turn_start.elapsed().as_secs(), turn_budget) {
                    crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::Deadline);
                    log_trajectory(club, history, &answer, hop, true, verdicts.reward());
                    observed_outcome!(
                        TurnOutcome::stopped(answer, TurnStopReason::Deadline, hop)
                            .with_stop_notice(format!("Turn deadline reached after {hop} hop(s).")),
                        "deadline"
                    );
                }
                crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::Answer);
                log_trajectory(club, history, &answer, hop, false, verdicts.reward());
                file_report(
                    club,
                    registry.current_workspace(),
                    history,
                    &answer,
                    &registry.store,
                    &registry.session_id,
                );
                write_exp(
                    "answer",
                    true,
                    hop,
                    turn_counters!(
                        markup_replies,
                        loops.spin(),
                        errors.streak(),
                        duplicate_inspection_results,
                        duplicate_inspection_bytes_saved,
                        action_capsule_metrics,
                    ),
                );
                observed_outcome!(TurnOutcome::answer(answer, hop), "answer");
            }
            crate::agent::club::ClubReply::Calls(mut calls) => {
                let mut replay_mutated = infer_missing_str_replace_paths(
                    &mut calls,
                    history,
                    registry.current_workspace(),
                );
                let autotest_added = if registry.has_tool("run_tests")
                    && crate::agent::tools::build::has_detectable_test_runner(
                        registry.current_workspace(),
                    ) {
                    super::task_mode::append_test_after_write(&mut calls, hop)
                } else {
                    false
                };
                let mut raised: Vec<book::Raise> = Vec::new();
                cues.observe_calls(calls.iter().map(|call| call.name.as_str()));
                if let Some(origin) = research_origin.as_deref() {
                    for call in &mut calls {
                        if call.name == "web_search"
                            && let Some(args) = call.args.as_object_mut()
                        {
                            args.insert("_research_origin".into(), Value::String(origin.into()));
                            replay_mutated = true;
                        }
                    }
                }
                let private_reasoning = crate::agent::club::take_pending_tool_reasoning();
                let tool_content = crate::agent::club::take_pending_tool_content();
                let pending_responses_replay = crate::agent::club::take_pending_responses_replay();
                let reasoned = private_reasoning
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
                    || pending_responses_replay
                        .as_ref()
                        .is_some_and(|replay| replay.has_reasoning())
                    || club
                        .token_usage()
                        .is_some_and(|usage| usage.last_reasoning > 0);
                let quiet_tools_expected = club.expects_quiet_tool_calls()
                    || club.reasoning_effort().is_some_and(|effort| {
                        let e = effort.trim();
                        !e.is_empty()
                            && !matches!(e.to_ascii_lowercase().as_str(), "none" | "off" | "0")
                    });
                let silence_note = silence.observe_for_seat(
                    tool_content.as_deref(),
                    &calls,
                    reasoned,
                    quiet_tools_expected,
                );
                let repaired_call_ids = normalize_tool_call_ids(&mut calls, history, hop);
                if repaired_call_ids > 0 {
                    replay_mutated = true;
                    let _ = events.send(TurnEvent::Notice(format!(
                        "tool-call identity repair: normalized {repaired_call_ids}/{} blank, duplicate, or reused provider ID(s) on hop {hop}",
                        calls.len()
                    )));
                }
                let responses_replay = pending_responses_replay.and_then(|replay| {
                    if replay_mutated {
                        None
                    } else if autotest_added {
                        let added = calls.last()?;
                        Some(replay.with_appended_call(
                            history,
                            &calls,
                            tool_content.as_deref().unwrap_or(""),
                            added,
                        ))
                    } else {
                        Some(replay)
                    }
                });
                let hop_path_active = slot_watcher.hop_path_active(competition);
                let (
                    mutation_this_hop,
                    outcome_this_hop,
                    wait_or_progress_this_hop,
                    burns_budget_this_hop,
                ) = hop_budget_flags_for_loop(
                    hop_budget_classify_applied(competition, hop_path_active),
                    &calls,
                );
                if hop_path_active {
                    slot_watcher.take_just_notified();
                    publish_slot_telemetry(
                        events,
                        &slot_watcher,
                        competition,
                        &mut published_slot_telemetry,
                    );
                }
                if calls.iter().any(|c| c.id.starts_with("prose_")) {
                    let _ = events.send(TurnEvent::SuppressPartial);
                }
                let loop_batch = loops.before_dispatch(
                    &calls,
                    book::l_loops::anti_spin_counts_batch(
                        mutation_this_hop,
                        outcome_this_hop,
                        wait_or_progress_this_hop,
                        burns_budget_this_hop,
                    ),
                    &mut raised,
                );
                raised.extend(mutation_thrash.observe(&calls));
                let progress_bytes_before =
                    trajectory::mutation_byte_snapshot(registry.current_workspace(), &calls);
                let progress_workspace_before = calls
                    .iter()
                    .any(|call| {
                        is_mutation_call(call) || matches!(call.name.as_str(), "shell" | "proc_run")
                    })
                    .then(|| workspace_activity_fingerprint(registry.current_workspace()))
                    .flatten();
                let acceptance_workspace_before = task_accept_cmd
                    .as_ref()
                    .and_then(|_| workspace_evidence_sha256(registry.current_workspace()));
                let action_batch = if action_capsule_mode.active() {
                    let capsule_started = Instant::now();
                    let batch = ActionBatch::from_calls(
                        &calls,
                        action_capsule_mode,
                        registry.current_workspace(),
                    );
                    if let Some(batch) = &batch {
                        action_capsule_metrics
                            .note_preflight(capsule_started.elapsed(), batch.count());
                    }
                    batch
                } else {
                    None
                };
                let deny_actions = if let Some(batch) = &action_batch {
                    let _ = events.send(TurnEvent::Notice(batch.preview_notice()));
                    if action_capsule_mode.needs_approval() {
                        let wait_started = Instant::now();
                        let decision = crate::agent::approval::ask(
                            crate::agent::approval::ApprovalScope::ActionBatch(
                                batch.approval_key().to_string(),
                            ),
                            &batch.approval_prompt(),
                        );
                        action_capsule_metrics.note_approval_wait(wait_started.elapsed());
                        let denied = matches!(decision, crate::agent::approval::Decision::Deny);
                        if denied {
                            action_capsule_metrics.note_denied(batch.count());
                            let _ = events.send(TurnEvent::Notice(format!(
                                "action capsule denied · {} scoped operation(s) were not dispatched",
                                batch.count()
                            )));
                        }
                        denied
                    } else {
                        false
                    }
                } else {
                    false
                };
                crate::agent::turn::phase::mark("tool_checkpoint");
                if let Some(checkpoint) = history_checkpoint {
                    let mut durable_prefix = history.clone();
                    durable_prefix.push(ChatMsg::assistant_calls_with_reasoning(
                        calls.clone(),
                        private_reasoning.clone(),
                    ));
                    if let Err(error) = checkpoint(&durable_prefix) {
                        let message = format!(
                            "tool batch not started: could not durably checkpoint intent: {error}"
                        );
                        let _ = events.send(TurnEvent::Notice(message.clone()));
                        write_exp(
                            "checkpoint_failure",
                            false,
                            hop,
                            turn_counters!(
                                markup_replies,
                                loops.spin(),
                                errors.streak(),
                                duplicate_inspection_results,
                                duplicate_inspection_bytes_saved,
                                action_capsule_metrics,
                            ),
                        );
                        observed_failure!(
                            TurnFailure::new(message, TurnStopReason::CheckpointFailure, hop),
                            "checkpoint_failure"
                        );
                    }
                }
                if !hooks.is_empty() && calls.len() > 1 && !hooks_serial_notice_sent {
                    hooks_serial_notice_sent = true;
                    let _ = events.send(TurnEvent::Notice(
                        "lifecycle hooks configured (hooks.json) — tool batches run serial while hooks are active"
                            .to_string(),
                    ));
                }
                let parallel = hooks.is_empty()
                    && parallel_allowed(action_capsule_mode, registry.workspace_boundary(), &calls);
                let hooks = &hooks;
                let action_batch_ref = action_batch.as_ref();
                let sandbox_receipts = std::sync::Mutex::new(vec![None; calls.len()]);
                let mut dispatch_one = |index: usize, call: &ToolCall, gate: &AtomicBool| {
                    super::exec::set_sandbox_receipt(None);
                    let _ = events.send(TurnEvent::ToolCall {
                        id: ToolEventId(call.id.clone()),
                        name: call.name.clone(),
                        args_summary: summarize_args(&call.args),
                    });
                    crate::agent::tools::graph::emit_requested(
                        events,
                        &ToolEventId(call.id.clone()),
                        &call.name,
                        &call.args,
                    );
                    let preview = action_batch_ref.and_then(|batch| batch.contains(index));
                    let mut dispatch_elapsed = None;
                    let denied_this = deny_actions && preview.is_some();
                    let result = if denied_this {
                        format!(
                            "action capsule denied — {} not executed",
                            preview.expect("checked is_some").tool
                        )
                    } else {
                        let outer_id = ToolEventId(call.id.clone());
                        let call_started = Instant::now();
                        super::exec::take_tool_idle_escalation();
                        super::exec::take_watchdog_release();
                        let mut result = dispatch_with_hooks_events_cancel(
                            registry,
                            hooks,
                            &call.name,
                            &call.args,
                            Some((&outer_id, events)),
                            Some(gate),
                        );
                        if super::exec::take_tool_idle_escalation() {
                            trajectory::note_escalation(hop, "tool_idle");
                            let _ = events.send(TurnEvent::Notice(
                                "tool_idle: silent tool failed; child tree termination requested; turn continues"
                                    .into(),
                            ));
                            result = format!(
                                "tool error: tool_idle: silence limit reached; child tree termination requested\n{result}\n{}",
                                super::book::p_processes::TOOL_IDLE.cells()
                            );
                        }
                        match super::exec::take_watchdog_release() {
                            Some(super::exec::Release::Stop) => {
                                trajectory::note_escalation(hop, "loop_watchdog");
                                let _ = events.send(TurnEvent::Notice(
                                    "loop watchdog: the call the turn was wedged on was stopped; turn continues"
                                        .into(),
                                ));
                                result = format!(
                                    "tool error: loop watchdog: the harness saw no progress on this call and stopped it\n{result}\n{}",
                                    super::book::st_connected::WATCHDOG_STOP.cells()
                                );
                            }
                            Some(super::exec::Release::HandOff) => {
                                trajectory::note_escalation(hop, "loop_watchdog");
                                let _ = events.send(TurnEvent::Notice(
                                    "loop watchdog: the call the turn was wedged on was handed to the background; turn continues"
                                        .into(),
                                ));
                            }
                            None => {}
                        }
                        let elapsed = call_started.elapsed();
                        timing.note_tool_call(&call.name, elapsed);
                        dispatch_elapsed = Some(elapsed);
                        result
                    };
                    if let Some((preview, elapsed)) = preview.zip(dispatch_elapsed) {
                        let _ = events.send(TurnEvent::Notice(
                            preview.receipt(&result, elapsed.as_millis()),
                        ));
                    }
                    let outcome = registry.executed_outcome(call, &result, denied_this);
                    crate::agent::tools::graph::emit_returned(
                        events,
                        &ToolEventId(call.id.clone()),
                        &call.name,
                        &result,
                        outcome,
                    );
                    let _ = events.send(TurnEvent::ToolResult {
                        id: ToolEventId(call.id.clone()),
                        name: call.name.clone(),
                        summary: if result.starts_with("tool error:") {
                            result.clone()
                        } else {
                            summarize_result(&result)
                        },
                        outcome,
                    });
                    let presents_to_stage = matches!(call.name.as_str(), "present" | "imagegen")
                        || (matches!(call.name.as_str(), "desktop" | "browser")
                            && call.args.get("action").and_then(Value::as_str)
                                == Some("screenshot"));
                    if outcome.execution == ExecutionOutcome::Succeeded
                        && presents_to_stage
                        && let Some((kind, label, url)) =
                            crate::ui::media::presentation_from_result(&result)
                    {
                        let _ = events.send(TurnEvent::Media { kind, label, url });
                    }
                    sandbox_receipts.lock().unwrap()[index] = super::exec::sandbox_receipt();
                    (result, dispatch_elapsed, outcome)
                };
                let segments = if !hooks.is_empty() || parallel {
                    Vec::new()
                } else {
                    batch_segments_for_dispatch(
                        action_capsule_mode,
                        registry.workspace_boundary(),
                        &calls,
                    )
                };
                let segmented = segments.iter().any(|segment| segment.len() > 1);
                crate::agent::turn::phase::mark("tool_dispatch");
                let tool_wait_started = Instant::now();
                let results: Vec<(String, Option<Duration>, ToolOutcome)> =
                    with_turn_deadline_cancel(cancel, turn_deadline, |dispatch_cancel| {
                        if parallel {
                            dispatch_parallel_segment(
                                registry,
                                hooks,
                                &calls,
                                0,
                                hop,
                                deny_actions,
                                events,
                                dispatch_cancel,
                                action_batch_ref,
                                &sandbox_receipts,
                            )
                        } else if segmented {
                            let mut results = Vec::with_capacity(calls.len());
                            let mut any_write_succeeded = false;
                            for segment in segments {
                                if segment.len() > 1 {
                                    let seg_calls = &calls[segment.clone()];
                                    let seg_results = dispatch_parallel_segment(
                                        registry,
                                        hooks,
                                        seg_calls,
                                        segment.start,
                                        hop,
                                        deny_actions,
                                        events,
                                        dispatch_cancel,
                                        action_batch_ref,
                                        &sandbox_receipts,
                                    );
                                    if seg_calls.iter().zip(seg_results.iter()).any(
                                        |(call, out)| {
                                            is_mutation_call(call)
                                                && out.2.execution == ExecutionOutcome::Succeeded
                                        },
                                    ) {
                                        any_write_succeeded = true;
                                    }
                                    results.extend(seg_results);
                                } else {
                                    let index = segment.start;
                                    let call = &calls[index];
                                    let out = if call.id.starts_with("call_autotest_")
                                        && !any_write_succeeded
                                    {
                                        (
                                            "skipped auto-test: no edit succeeded in this batch"
                                                .to_string(),
                                            Some(Duration::ZERO),
                                            ToolOutcome {
                                                execution: ExecutionOutcome::NotStarted,
                                                verification: VerificationOutcome::NotApplicable,
                                            },
                                        )
                                    } else {
                                        dispatch_one(index, call, dispatch_cancel)
                                    };
                                    if is_mutation_call(call)
                                        && out.2.execution == ExecutionOutcome::Succeeded
                                    {
                                        any_write_succeeded = true;
                                    }
                                    results.push(out);
                                }
                            }
                            results
                        } else {
                            let mut any_write_succeeded = false;
                            calls
                                .iter()
                                .enumerate()
                                .map(|(index, call)| {
                                    let out = if call.id.starts_with("call_autotest_")
                                        && !any_write_succeeded
                                    {
                                        (
                                            "skipped auto-test: no edit succeeded in this batch"
                                                .to_string(),
                                            Some(Duration::ZERO),
                                            ToolOutcome {
                                                execution: ExecutionOutcome::NotStarted,
                                                verification: VerificationOutcome::NotApplicable,
                                            },
                                        )
                                    } else {
                                        dispatch_one(index, call, dispatch_cancel)
                                    };
                                    if is_mutation_call(call)
                                        && out.2.execution == ExecutionOutcome::Succeeded
                                    {
                                        any_write_succeeded = true;
                                    }
                                    out
                                })
                                .collect()
                        }
                    });
                if parallel || segmented {
                    for (call, (_, elapsed, _)) in calls.iter().zip(results.iter()) {
                        if let Some(elapsed) = elapsed {
                            timing.note_tool_call(&call.name, *elapsed);
                        }
                    }
                }
                let dispatch_wall = tool_wait_started.elapsed();
                let tool_shares = tool_wall_shares(
                    &results
                        .iter()
                        .map(|(_, elapsed, _)| elapsed.map_or(0, |d| d.as_millis()))
                        .collect::<Vec<_>>(),
                    dispatch_wall.as_millis(),
                );
                timing.last_tool_end = Some(turn_start.elapsed().as_millis());
                let cycle_observation = loops.cycle_observation(&loop_batch, &calls, &results);
                loops.observe_outcome(&loop_batch, &calls, &results);
                let all_errored = !results.is_empty()
                    && results
                        .iter()
                        .zip(calls.iter())
                        .all(|((result, _, _), call)| {
                            is_dispatch_failure(call, result)
                                && !classify::is_red_test_shell_run(call, result)
                        });
                let error_streak = errors.observe(all_errored);
                let sweep_note = number_sweep.observe(
                    calls
                        .iter()
                        .zip(results.iter())
                        .map(|(call, (_, _, outcome))| (call, outcome.execution)),
                );
                for (result, _, outcome) in results.iter() {
                    timing.note_tool_result(
                        !matches!(
                            outcome.execution,
                            ExecutionOutcome::NotStarted | ExecutionOutcome::Denied
                        ),
                        is_error_result(result),
                    );
                    if is_error_result(result) {
                        let mut classes = tool_errors_by_class.get();
                        classes.record(crate::knowledge::experience::classify_tool_error(result));
                        tool_errors_by_class.set(classes);
                    }
                }
                crate::agent::harness::trajectory::note_task_timing(
                    &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
                );
                let call_history_index = history.len();
                let mut assistant =
                    ChatMsg::assistant_calls_full(calls, private_reasoning, tool_content);
                assistant.responses_replay = responses_replay;
                history.push(assistant);
                let mut successful_mutation_this_hop = false;
                let mut cycle_state_changed_this_hop = false;
                let mut execution_blocked = None;
                post_write_verification.begin_batch();
                let mut compactor: Option<Option<Arc<dyn Club>>> = None;
                let mut overseer: Option<Option<Arc<dyn Club>>> = None;
                let mut digesting = Vec::new();
                let mut hop_momentum_cue: Option<String> = None;
                let batch_tested_after: Vec<bool> = {
                    let batch_calls = &history[call_history_index].tool_calls;
                    (0..batch_calls.len())
                        .map(|idx| {
                            batch_calls[idx + 1..]
                                .iter()
                                .enumerate()
                                .any(|(offset, next)| {
                                    let outcome = results[idx + 1 + offset].2;
                                    !matches!(
                                        outcome.execution,
                                        ExecutionOutcome::NotStarted | ExecutionOutcome::Denied
                                    ) && is_unscoped_run_tests(next)
                                })
                        })
                        .collect()
                };
                for (call_index, (result, dispatch_elapsed, tool_outcome)) in
                    results.into_iter().enumerate()
                {
                    if action_batch_ref.is_some_and(|batch| batch.contains(call_index).is_some())
                        && let Some(elapsed) = dispatch_elapsed
                    {
                        action_capsule_metrics.note_execution(elapsed);
                    }
                    let (call_id, result) = {
                        let call = &history[call_history_index].tool_calls[call_index];
                        let mut observers = PostWriteObservers {
                            diagnostic_counters: &post_edit_diagnostics,
                            verdicts: &mut verdicts,
                            rollout_recorder: &mut rollout_recorder,
                            verification: &mut post_write_verification,
                        };
                        let result = if tool_outcome.execution == ExecutionOutcome::Succeeded
                            && !batch_tested_after[call_index]
                        {
                            let (result, post_write) =
                                with_turn_deadline_cancel(cancel, turn_deadline, |verify_cancel| {
                                    post_write_verdict(
                                        registry,
                                        club,
                                        call,
                                        hop,
                                        result,
                                        &mut observers,
                                        verify_cancel,
                                    )
                                });
                            raised.extend(post_write);
                            result
                        } else {
                            if tool_outcome.execution == ExecutionOutcome::Succeeded {
                                post_write_settle_only(
                                    registry,
                                    club,
                                    call,
                                    hop,
                                    &result,
                                    &mut observers,
                                );
                            }
                            result
                        };
                        (call.id.clone(), result)
                    };
                    super::exec::set_sandbox_receipt(
                        sandbox_receipts.lock().unwrap()[call_index].take(),
                    );
                    let call = &history[call_history_index].tool_calls[call_index];
                    if execution_blocked.is_none() {
                        execution_blocked = execution_blocker(&call.name, &result);
                    }
                    publish_slot_telemetry(
                        events,
                        &slot_watcher,
                        competition,
                        &mut published_slot_telemetry,
                    );
                    if call.name == "code_mode" {
                        code_mode_calls.set(code_mode_calls.get().saturating_add(1));
                        if code_mode_receipt_is_recipe(&result, "repo_recon") {
                            code_mode_recipe_calls
                                .set(code_mode_recipe_calls.get().saturating_add(1));
                        }
                        if let Some((nested_calls, nested_bytes)) =
                            code_mode_receipt_metrics(&result)
                        {
                            code_mode_nested_calls
                                .set(code_mode_nested_calls.get().saturating_add(nested_calls));
                            code_mode_nested_output_bytes.set(
                                code_mode_nested_output_bytes
                                    .get()
                                    .saturating_add(nested_bytes),
                            );
                        }
                        if is_code_mode_policy_rejection(&result) {
                            code_mode_policy_rejections
                                .set(code_mode_policy_rejections.get().saturating_add(1));
                        }
                    }
                    let started = !matches!(
                        tool_outcome.execution,
                        ExecutionOutcome::NotStarted | ExecutionOutcome::Denied
                    );
                    let succeeded = tool_outcome.execution == ExecutionOutcome::Succeeded;
                    let mut call_fingerprint = CallFingerprint::new(registry.current_workspace());
                    if eval_owns_label() {
                        rollout_recorder.observe_task_verifier(
                            call,
                            tool_outcome,
                            &result,
                            started
                                && (is_mutation_call(call)
                                    || is_dependency_mutation_call(call)
                                    || matches!(
                                        call.name.as_str(),
                                        "shell" | "proc_run" | "spawn" | "delegate"
                                    )),
                        );
                    }

                    {
                        let errored = is_error_result(&result);
                        let verify = (started
                            && tool_outcome.verification != VerificationOutcome::NotApplicable)
                            .then_some(tool_outcome.verification)
                            .map(|v| match v {
                                VerificationOutcome::Passed => "passed",
                                VerificationOutcome::Failed => "failed",
                                VerificationOutcome::Inconclusive => "inconclusive",
                                VerificationOutcome::NotApplicable => "n/a",
                            });
                        if verify == Some("passed") {
                            crate::agent::harness::trajectory::note_verified(
                                turn_start.elapsed().as_millis() as u64,
                            );
                        }
                        let class = errored.then(|| {
                            crate::knowledge::experience::classify_tool_error(&result).label()
                        });
                        crate::agent::harness::trajectory::note_tool_outcome(
                            hop,
                            &call.name,
                            &call.args,
                            &result,
                            match tool_outcome.execution {
                                ExecutionOutcome::Succeeded => "ok",
                                ExecutionOutcome::NotStarted => "not_started",
                                ExecutionOutcome::Failed => "failed",
                                ExecutionOutcome::Denied => "denied",
                                ExecutionOutcome::Cancelled => "cancelled",
                                ExecutionOutcome::Panicked => "panicked",
                            },
                            errored,
                            class,
                            verify,
                            dispatch_elapsed.map(|d| d.as_millis()),
                            result.len(),
                        );
                        crate::agent::harness::trajectory::note_last_tool_attribution(
                            tool_shares[call_index],
                        );
                        if let Some(entry) = registry.routed_execution(call, &result) {
                            crate::agent::harness::trajectory::note_tool_routing(&entry.receipt);
                        }
                    }
                    if started && is_mutation_call(call) {
                        timing
                            .first_action
                            .get_or_insert(turn_start.elapsed().as_millis());
                        for path in crate::knowledge::cut::mutation_targets(&call.name, &call.args)
                        {
                            if looks_like_test_source_path(&path)
                                && let Some(base) =
                                    Path::new(&path).file_name().and_then(|n| n.to_str())
                            {
                                self_authored_test_basenames.insert(base.to_string());
                            }
                        }
                    }
                    if succeeded && is_mutation_call(call) {
                        if is_product_mutation_call(call) {
                            successful_mutation_this_hop = true;
                            cycle_state_changed_this_hop = true;
                            mutation_seen = true;
                            raised.extend(peripheral_fanout.observe(call));
                            if time_to_first_mutation_ms.get().is_none() {
                                time_to_first_mutation_ms
                                    .set(Some(turn_start.elapsed().as_millis() as u64));
                            }
                            crate::agent::harness::trajectory::note_first_action(
                                hop,
                                turn_start.elapsed().as_millis() as u64,
                            );
                            if mutation_requires_verification(call) {
                                verification_needed = true;
                                untested.note_edit_paths(&crate::knowledge::cut::mutation_targets(
                                    &call.name, &call.args,
                                ));
                                cues.note_edit();
                                prose_only_workspace_fingerprint = None;
                            } else {
                                prose_only_workspace_fingerprint =
                                    workspace_fingerprint(registry.current_workspace());
                            }
                            if let Some(cue) = momentum.observe_mutation() {
                                hop_momentum_cue = Some(cue);
                            }
                        }
                    } else if succeeded && is_dependency_mutation_call(call) {
                        mutation_seen = true;
                        cycle_state_changed_this_hop = true;
                        first_write_attempted = true;
                        untested.note_edit();
                        cues.note_edit();
                        if let Some(cue) = momentum.observe_mutation() {
                            hop_momentum_cue = Some(cue);
                        }
                        crate::agent::harness::trajectory::note_first_action(
                            hop,
                            turn_start.elapsed().as_millis() as u64,
                        );
                        if time_to_first_mutation_ms.get().is_none() {
                            time_to_first_mutation_ms
                                .set(Some(turn_start.elapsed().as_millis() as u64));
                        }
                    }
                    if registry.mutation_targets.is_opaque() {
                        green_verify_achieved = false;
                    }
                    let mut verifier_observed_for_momentum = false;
                    let proc_verify_outcome = if started
                        && succeeded
                        && matches!(call.name.as_str(), "proc_wait" | "proc_status")
                        && !result.starts_with("action capsule denied")
                        && !is_hook_blocked_result(&result)
                    {
                        call.args
                            .get("id")
                            .and_then(Value::as_u64)
                            .and_then(|id| {
                                crate::agent::tools::proc::observed_job_command_exit(
                                    registry.current_workspace(),
                                    id,
                                )
                            })
                            .and_then(|(cmd, clean)| {
                                let synthetic = ToolCall {
                                    id: String::new(),
                                    name: "shell".to_string(),
                                    args: serde_json::json!({ "command": cmd }),
                                };
                                book::v_verification::runs_explicit_verification_command(&synthetic)
                                    .then_some(if clean {
                                        VerificationOutcome::Passed
                                    } else {
                                        VerificationOutcome::Failed
                                    })
                            })
                    } else {
                        None
                    };
                    let routed_outcome = registry
                        .routed_execution(call, &result)
                        .map(|entry| entry.outcome.verification);
                    let resolved_outcome = match routed_outcome {
                        Some(VerificationOutcome::NotApplicable) | None => {
                            verification_outcome(call, &result)
                                .or(proc_verify_outcome)
                                .or(routed_outcome)
                        }
                        some => some,
                    };
                    if started && let Some(outcome) = resolved_outcome {
                        if matches!(
                            outcome,
                            VerificationOutcome::Passed | VerificationOutcome::Failed
                        ) {
                            verifier_observed_for_momentum = true;
                            if let Some(cue) =
                                momentum.observe_verifier(outcome == VerificationOutcome::Passed)
                            {
                                hop_momentum_cue = Some(cue);
                            }
                        }
                        if outcome == VerificationOutcome::Failed {
                            green_verify_achieved = false;
                            green_verify_nudge_emitted = false;
                            failed_checks += 1;
                        }
                        if let Some(raise) = red_streak.observe(outcome) {
                            raised.push(raise);
                        }
                        if outcome == VerificationOutcome::Passed
                            || (call.name == "shell"
                                && outcome == VerificationOutcome::Inconclusive)
                        {
                            let command = call
                                .args
                                .get("command")
                                .and_then(|command| command.as_str())
                                .unwrap_or(call.name.as_str());
                            cues.observe_clean_run(command);
                        }
                        if track_task_facts {
                            match outcome {
                                VerificationOutcome::Passed | VerificationOutcome::Inconclusive => {
                                    last_red_run = None;
                                }
                                VerificationOutcome::Failed
                                    if is_red_verifier_run(call, &result)
                                        || !is_error_result(&result) =>
                                {
                                    last_red_run = Some(book::v_verification::RedRun {
                                        workspace: call_fingerprint.get(),
                                        label: book::v_verification::run_label(call),
                                        tail: book::v_verification::tail_chars(
                                            &result,
                                            book::v_verification::RUN_TAIL_CHARS,
                                        ),
                                    });
                                }
                                _ => {}
                            }
                        }
                        let weak_self_authored = self_authored_verify_guard
                            && outcome == VerificationOutcome::Passed
                            && verification_targets_self_authored(
                                call,
                                &self_authored_test_basenames,
                            );
                        if weak_self_authored {
                            weak_verification_pending = true;
                        } else if verification_attempt_releases_gate(call, outcome)
                            && (outcome == VerificationOutcome::Failed
                                || !verification_result_has_known_gap(&result))
                        {
                            verification_needed = false;
                            attempted_opaque_generation =
                                registry.mutation_targets.opaque_generation();
                            verification_attempt_workspace_fingerprint = call_fingerprint.get();
                            if is_completion_green(outcome, mutation_seen)
                                && verification_is_completion_sufficient(call)
                            {
                                green_verify_achieved = true;
                            }
                        } else {
                        }
                    }
                    if !verifier_observed_for_momentum
                        && !(succeeded
                            && (is_mutation_call(call) || is_dependency_mutation_call(call)))
                        && let Some(cue) = momentum.observe_tool(succeeded)
                    {
                        hop_momentum_cue = Some(cue);
                    }
                    let self_authored_only = self_authored_verify_guard
                        && verification_outcome(call, &result) == Some(VerificationOutcome::Passed)
                        && verification_targets_self_authored(call, &self_authored_test_basenames);
                    if started
                        && (proc_verify_outcome.is_some()
                            || book::v_verification::is_test_attempt(
                                registry,
                                call,
                                &result,
                                self_authored_only,
                            ))
                    {
                        untested.note_attempt(call_fingerprint.get());
                    } else if started
                        && !(self_authored_verify_guard
                            && verification_targets_self_authored(
                                call,
                                &self_authored_test_basenames,
                            ))
                        && untested.note_deliverable_run(call, succeeded, || call_fingerprint.get())
                    {
                        verification_needed = false;
                        attempted_opaque_generation = registry.mutation_targets.opaque_generation();
                        verification_attempt_workspace_fingerprint = call_fingerprint.get();
                    }
                    if track_task_facts && succeeded && shell_runs_tests_anywhere(call) {
                        last_red_run = None;
                    }
                    if !succeeded && is_mutation_call(call) {
                        autotest_hop_failed = hop;
                    }
                    if is_mutation_call(call) {
                        autotest_green = None;
                    }
                    if end_at_green
                        && succeeded
                        && autotest_hop_failed != hop
                        && (call.id.starts_with("call_autotest_")
                            || (mutation_seen && is_unscoped_run_tests(call)))
                        && verification_outcome(call, &result) != Some(VerificationOutcome::Failed)
                    {
                        autotest_green = super::task_mode::full_green_line(&result);
                    }
                    if succeeded
                        && (confirm_green_runs > 0 || confirm_green_on_chance)
                        && verification_outcome(call, &result) != Some(VerificationOutcome::Failed)
                    {
                        if is_verification_call(call)
                            || is_progress_verifier_call(&call.name, &call.args)
                        {
                            last_green_run = Some(book::v_verification::GreenRun {
                                call: call.clone(),
                                workspace: call_fingerprint.get(),
                                substitute: false,
                            });
                        } else if book::v_verification::test_run_behind_fallback(call)
                            && registry.has_tool("run_tests")
                        {
                            last_green_run = Some(book::v_verification::GreenRun {
                                call: ToolCall {
                                    id: "confirm_green".into(),
                                    name: "run_tests".into(),
                                    args: serde_json::json!({}),
                                },
                                workspace: call_fingerprint.get(),
                                substitute: true,
                            });
                        }
                    }
                    let routing = registry
                        .take_routed_execution(call, &result)
                        .map(|entry| entry.receipt);
                    if tool_outcome.verification != VerificationOutcome::NotApplicable {
                        live_research.observe(
                            call,
                            tool_outcome,
                            &result,
                            &history[call_history_index].content,
                            &club.resolved_route_identity(),
                        );
                    }
                    let produced_bytes = result.len() as u64;
                    if succeeded && is_mutation_call(call) && confirm_green_on_chance {
                        crate::knowledge::cut::for_each_mutation_target_path(
                            &call.name,
                            &call.args,
                            |path| {
                                edited_paths.insert(path.to_owned());
                                false
                            },
                        );
                    }
                    if succeeded
                        && is_mutation_call(call)
                        && let Some(raise) = book::v_verification::out_of_scope_fact(
                            edit_scope.as_deref(),
                            registry.current_workspace(),
                            call,
                            &mut edit_scope_noted,
                        )
                    {
                        raised.push(raise);
                    }
                    let (result, native_media) =
                        crate::agent::tools::vision::take_native_tool_media(result);
                    let capped = cap_tool_output_owned(result, ctx_window);
                    let identity = inspection_identity_for_offload(call, &capped);
                    if compactor
                        .as_ref()
                        .and_then(|c| c.as_ref())
                        .is_some_and(|c| {
                            super::compact::is_compact_url_label(c.label())
                                && super::compact::compact_url_in_cooldown()
                        })
                    {
                        compactor = None;
                    }
                    let digest_body = (digesting.len() < super::compactor::per_hop()
                        && eager_offload_can_park(&call.name, &capped)
                        && compactor
                            .get_or_insert_with(|| {
                                super::compactor::compactor(club, &registry.aux_clubs)
                            })
                            .is_some())
                    .then(|| {
                        let named = identity.clone().unwrap_or_else(|| call.name.clone());
                        (named, capped.clone())
                    });
                    let off = eager_offload_tool_result(&call.name, capped, identity.as_deref());
                    if off.offloaded {
                        eager_offload_results.set(eager_offload_results.get().saturating_add(1));
                        eager_offload_bytes_saved.set(
                            eager_offload_bytes_saved
                                .get()
                                .saturating_add(off.bytes_saved),
                        );
                    }
                    background::produced(&call_id, produced_bytes, off.content.len() as u64);
                    let digest_label = off
                        .offloaded
                        .then(|| crate::agent::harness::handle_store::receipt_handle(&off.content))
                        .flatten();
                    let handoff = super::compactor::handoff_job(&off.content)
                        .map(|job| (job, off.content.clone(), call.name.clone()));
                    let mut tool_msg = ChatMsg::tool(call_id, off.content)
                        .with_tool_receipt(call, tool_outcome)
                        .with_routing_receipt(routing)
                        .with_verified_workspace(
                            registry.current_workspace(),
                            history[call_history_index].tool_calls.len() == 1,
                        );
                    let had_native_media = !native_media.is_empty();
                    if had_native_media {
                        tool_msg.attachments = native_media.into();
                    }
                    history.push(tool_msg);
                    if had_native_media {
                        let max_images = std::env::var("ANGEL_VISION_NATIVE_MAX_IMAGES")
                            .ok()
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if max_images > 0 {
                            let mut total_images: usize = history
                                .iter()
                                .filter(|m| m.role == ChatRole::Tool)
                                .map(|m| m.attachments.len())
                                .sum();
                            if total_images > max_images {
                                if env_flag(
                                    "ANGEL_VISION_ROLLING_COMPRESS",
                                    crate::agent::tools::vision::vision_smartcell_enabled(),
                                ) {
                                    crate::agent::tools::vision::smartcell::compact_rolling_tool_images(
                                        history,
                                        max_images,
                                    );
                                } else {
                                    for msg in history.iter_mut() {
                                        if total_images <= max_images {
                                            break;
                                        }
                                        if msg.role == ChatRole::Tool && !msg.attachments.is_empty()
                                        {
                                            total_images =
                                                total_images.saturating_sub(msg.attachments.len());
                                            msg.attachments = std::sync::Arc::from([]);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if off.offloaded
                        && let (Some((named, body)), Some(Some(helper))) = (digest_body, &compactor)
                    {
                        registry.auxiliary.utility_entered("treebeard_digest");
                        digesting.push(super::compactor::start(
                            helper,
                            registry.current_workspace().to_path_buf(),
                            history.len() - 1,
                            digest_label.as_deref().unwrap_or(&named),
                            &named,
                            &body,
                        ));
                    }
                    if let Some((job, facts, tool)) = handoff {
                        if overseer.as_ref().and_then(|c| c.as_ref()).is_some_and(|c| {
                            super::compact::is_compact_url_label(c.label())
                                && super::compact::compact_url_in_cooldown()
                        }) {
                            overseer = None;
                        }
                        let helper = overseer
                            .get_or_insert_with(|| {
                                super::compactor::overseer(club, &registry.aux_clubs)
                            })
                            .clone();
                        let _ = events.send(TurnEvent::Notice(format!(
                            "tool hand-off: {tool} ran past its limit and now runs as background {job} (nothing stopped){}",
                            if helper.is_some() {
                                "; the local helper is reading it"
                            } else {
                                ""
                            }
                        )));
                        if let Some(helper) = helper {
                            registry.auxiliary.utility_entered("treebeard_overseer");
                            digesting.push(super::compactor::start_handoff(
                                &helper,
                                registry.current_workspace().to_path_buf(),
                                history.len() - 1,
                                &job,
                                &facts,
                            ));
                        }
                    }
                }
                if !digesting.is_empty() {
                    let label = compactor
                        .as_ref()
                        .and_then(Option::as_ref)
                        .or(overseer.as_ref().and_then(Option::as_ref))
                        .map(|helper| helper.label().to_string())
                        .unwrap_or_default();
                    let (landed, rolling) =
                        super::compactor::attach_ready(history, std::mem::take(&mut digesting));
                    rolling_digests.pending.extend(rolling);
                    eager_offload_bytes_saved.set(
                        eager_offload_bytes_saved
                            .get()
                            .saturating_sub(landed.bytes as u64),
                    );
                    let _ = events.send(TurnEvent::Notice(format!(
                        "treebeard: {label} digested {} output(s){}{}",
                        landed.landed,
                        if landed.rolling > 0 {
                            format!(", {} rolling", landed.rolling)
                        } else {
                            String::new()
                        },
                        if landed.missed > 0 {
                            format!(", {} failed", landed.missed)
                        } else {
                            String::new()
                        }
                    )));
                }
                if cache_stable {
                    let tail_dedup =
                        maybe_dedupe_tail_inspection_results(history, call_history_index + 1);
                    duplicate_inspection_results =
                        duplicate_inspection_results.saturating_add(tail_dedup.results);
                    duplicate_inspection_bytes_saved =
                        duplicate_inspection_bytes_saved.saturating_add(tail_dedup.bytes_saved);
                    if tail_dedup.results > 0
                        && !cache_lock_combo_stamped
                        && env_flag("ANGEL_BOOK_CUES", true)
                        && let Some(last) = history.last_mut()
                    {
                        cache_lock_combo_stamped = true;
                        let stamp = super::book::d12345678_combos::CACHE_LOCK.cells();
                        let updated = format!("{}\n{stamp}", last.content);
                        last.content = updated.into();
                    }
                }
                let last_tool_index = history.len() - 1;
                timing.note_tool_batch(tool_wait_started.elapsed());
                timing.tool_member_ms += tool_shares.iter().sum::<u128>();
                debug_assert_eq!(
                    timing.tool_ms,
                    timing.tool_member_ms
                        + timing
                            .finish(turn_start.elapsed().as_millis())
                            .tool_overhead_ms
                );
                let progress_mutated = progress_bytes_before
                    != trajectory::mutation_byte_snapshot(
                        registry.current_workspace(),
                        &history[call_history_index].tool_calls,
                    )
                    || progress_workspace_before.is_some_and(|before| {
                        workspace_activity_fingerprint(registry.current_workspace())
                            .is_some_and(|after| before != after)
                    });
                crate::agent::harness::trajectory::note_progress_hop(progress_mutated);
                workspace_mutated_seen |= mutation_seen || progress_mutated;
                if let Some(clock_note) = super::task_mode::elapsed_clock_checkpoint_note(
                    turn_start.elapsed().as_secs(),
                    workspace_mutated_seen,
                    &mut next_clock_checkpoint_idx,
                ) {
                    let _ = events.send(TurnEvent::Notice(clock_note.clone()));
                    let updated = format!("{}\n\n{clock_note}", history[last_tool_index].content);
                    history[last_tool_index].content = updated.into();
                }
                let _ = events.send(TurnEvent::Momentum(momentum.snapshot()));
                if let Some(cue) = hop_momentum_cue {
                    let updated = format!("{}\n{cue}", history[last_tool_index].content);
                    history[last_tool_index].content = updated.into();
                }
                {
                    let missing_paths = super::sentinel::missing_artifact_paths(
                        &sentinel_artifacts,
                        registry.current_workspace(),
                    );
                    let verdict = sentinel.observe(super::sentinel::Observation {
                        elapsed: turn_start.elapsed(),
                        mutated_this_hop: successful_mutation_this_hop,
                        green: green_verify_achieved,
                        artifacts_missing: (!sentinel_artifacts.is_empty())
                            .then_some(missing_paths.len()),
                    });
                    if verdict != super::sentinel::Verdict::Quiet {
                        let _ = events.send(TurnEvent::Notice(verdict.describe()));
                        let missing_evidence = missing_paths
                            .iter()
                            .take(4)
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        if matches!(verdict, super::sentinel::Verdict::Drift { .. })
                            && sentinel.intervene_armed()
                            && !first_write_attempted
                            && !successful_mutation_this_hop
                            && !first_write_nudge_emitted
                        {
                            first_write_nudge_emitted = true;
                            raised.push(book::Raise::new(
                                book::d3456_advisories::FIRST_WRITE,
                                format!(
                                    "half the {turn_budget}s budget spent before the first edit; \
                                     named deliverables still missing: {missing_evidence}"
                                ),
                            ));
                        }
                        if matches!(verdict, super::sentinel::Verdict::Drift { .. })
                            && sentinel.intervene_armed()
                            && !missing_paths.is_empty()
                            && (first_write_attempted || successful_mutation_this_hop)
                        {
                            raised.push(book::Raise::new(
                                book::v_verification::ACCEPTANCE,
                                format!(
                                    "named deliverables still missing at half the {turn_budget}s \
                                     budget: {missing_evidence}"
                                ),
                            ));
                        }
                        if matches!(verdict, super::sentinel::Verdict::Deliver { .. })
                            && sentinel.intervene_armed()
                            && !missing_paths.is_empty()
                            && !final_mile_active
                        {
                            raised.push(book::Raise::new(
                                book::d3456_advisories::FINAL_MILE,
                                format!(
                                    "85% of the {turn_budget}s budget spent; named deliverables \
                                     still missing: {missing_evidence} — land them now"
                                ),
                            ));
                        }
                    }
                }
                live_research.flush();
                loops.after_hop(
                    &loop_batch,
                    cycle_observation,
                    progress_mutated,
                    cycle_state_changed_this_hop,
                    &mut raised,
                );
                handle_unproductive_streak!();
                if let Some(note) = execution_blocked {
                    crate::agent::harness::trajectory::note_task_timing(
                        &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
                    );
                    crate::agent::harness::trajectory::note_stop_reason(
                        TurnStopReason::ExecutionBlocked,
                    );
                    log_trajectory(club, history, &note, hop, true, verdicts.reward());
                    write_exp(
                        "execution_blocked",
                        false,
                        hop,
                        turn_counters!(
                            markup_replies,
                            loops.spin(),
                            errors.streak(),
                            duplicate_inspection_results,
                            duplicate_inspection_bytes_saved,
                            action_capsule_metrics,
                        ),
                    );
                    observed_failure!(
                        TurnFailure::new(note, TurnStopReason::ExecutionBlocked, hop),
                        "execution_blocked"
                    );
                }
                if let Some(notify) = slot_watcher.pending_notify()
                    && watcher_announced.insert(notify.id.clone())
                {
                    let _ = events.send(TurnEvent::Notice(notify.injection_text()));
                    history.push(ChatMsg::harness(book::k_competition::watcher_turn(
                        registry.current_workspace(),
                        &notify,
                    )));
                }
                crate::knowledge::cut::sweep();
                let acceptance_workspace_after = task_accept_cmd
                    .as_ref()
                    .and_then(|_| workspace_evidence_sha256(registry.current_workspace()));
                let verify_after_hop = task_accept_cmd.is_some()
                    && match (
                        acceptance_workspace_before,
                        acceptance_workspace_after.clone(),
                    ) {
                        (Some(before), Some(after)) => before != after,
                        _ => successful_mutation_this_hop,
                    };
                if book_cues_enabled && weak_verification_pending && !weak_verification_told {
                    weak_verification_told = true;
                    raised.push(book::Raise::new(book::d3456_advisories::WEAK, None));
                }
                weak_verification_pending = false;
                if book_cues_enabled && green_verify_achieved && !green_verify_nudge_emitted {
                    green_verify_nudge_emitted = true;
                    raised.push(book::Raise::new(
                        if competition {
                            book::k_competition::WINNER_BANK
                        } else {
                            book::d3456_advisories::GREEN
                        },
                        None,
                    ));
                }
                if first_write_limit > 0 && !first_write_attempted {
                    if successful_mutation_this_hop {
                        first_write_attempted = true;
                    } else {
                        let burned = history[call_history_index]
                            .tool_calls
                            .iter()
                            .filter(|call| is_free_form_recon(call))
                            .count();
                        prewrite_calls = prewrite_calls.saturating_add(burned);
                        if burned > 0
                            && prewrite_calls >= first_write_limit
                            && !first_write_nudge_emitted
                        {
                            first_write_nudge_emitted = true;
                            raised.push(book::Raise::new(
                                if competition && task_pace == TaskPace::Rapid {
                                    book::k_competition::FIRST_WRITE_RAPID
                                } else {
                                    book::d3456_advisories::FIRST_WRITE
                                },
                                format!(
                                    "{prewrite_calls} inspection call(s) before the first edit"
                                ),
                            ));
                        }
                    }
                }
                if green_verify_achieved && successful_mutation_this_hop {
                    if competition {
                        raised.push(book::Raise::new(
                            book::k_competition::CANDIDATE_CHANGED,
                            None,
                        ));
                    }
                    green_verify_achieved = false;
                    green_verify_nudge_emitted = false;
                }
                if post_edit_review && successful_mutation_this_hop && !post_edit_logic_reviewed {
                    post_edit_logic_reviewed = true;
                    raised.push(book::Raise::new(book::d3456_advisories::POST_EDIT, None));
                }
                if book::d3456_advisories::rejects_inspection(
                    final_mile_active,
                    verification_needed,
                    &history[call_history_index].tool_calls,
                ) {
                    raised.push(book::Raise::page(
                        book::d3456_advisories::FINAL_MILE,
                        book::d3456_advisories::FINAL_MILE_AGAIN,
                        None,
                    ));
                }
                if book::d3456_advisories::should_activate_final_mile(
                    max_hops,
                    hop,
                    final_mile_hops,
                    mutation_seen,
                    final_mile_active,
                ) {
                    final_mile_active = true;
                    let remaining = max_hops.unwrap_or(hop).saturating_sub(hop);
                    raised.push(book::Raise::new(
                        book::d3456_advisories::FINAL_MILE,
                        format!("{remaining} bounded hop(s) remaining"),
                    ));
                }
                if verify_after_hop && let Some(command) = task_accept_cmd.as_deref() {
                    let proof = book::v_verification::run_task_accept(
                        command,
                        registry.current_workspace(),
                    );
                    accept_post_checks += 1;
                    accept_post_ms += proof.elapsed_ms;
                    accept_last_post_result = Some(proof.result_class);
                    accept_last_summary = Some(proof.summary.clone());
                    let workspace_after_gate =
                        workspace_evidence_sha256(registry.current_workspace());
                    accept_last_checked_workspace =
                        match (acceptance_workspace_after.clone(), workspace_after_gate) {
                            (Some(before), Some(after)) if before == after => Some(after),
                            _ => None,
                        };
                    if proof.passed {
                        crate::agent::harness::trajectory::note_verified(
                            turn_start.elapsed().as_millis() as u64,
                        );
                        time_to_green_ms.set(Some(turn_start.elapsed().as_millis() as u64));
                        let mut answer = book::q_stop::ACCEPTED.replace("{hop}", &hop.to_string());
                        let notes =
                            with_turn_deadline_cancel(cancel, turn_deadline, |verify_cancel| {
                                finish_post_write_verification(
                                    registry,
                                    club,
                                    hop,
                                    &mut post_write_verification,
                                    &mut verdicts,
                                    &mut rollout_recorder,
                                    verify_cancel,
                                )
                            });
                        for note in notes {
                            answer.push_str(&format!("\n\n{note}"));
                        }
                        let _ = events.send(TurnEvent::Notice(proof.summary));
                        history.push(ChatMsg::assistant(answer.clone()));
                        crate::agent::harness::trajectory::note_task_timing(
                            &timing.finish_with_history(turn_start.elapsed().as_millis(), history),
                        );
                        crate::agent::harness::trajectory::note_stop_reason(TurnStopReason::Answer);
                        log_trajectory(club, history, &answer, hop, false, verdicts.reward());
                        file_report(
                            club,
                            registry.current_workspace(),
                            history,
                            &answer,
                            &registry.store,
                            &registry.session_id,
                        );
                        write_exp(
                            "accept_cmd",
                            true,
                            hop,
                            turn_counters!(
                                markup_replies,
                                loops.spin(),
                                errors.streak(),
                                duplicate_inspection_results,
                                duplicate_inspection_bytes_saved,
                                action_capsule_metrics,
                            ),
                        );
                        observed_outcome!(TurnOutcome::answer(answer, hop), "accept_cmd");
                    } else if let Some(fact) = proof.fact() {
                        let _ = events.send(TurnEvent::Notice(proof.summary.clone()));
                        if fact.route == book::v_verification::FLAKY {
                            raised.push(fact);
                        }
                    }
                }
                if book_cues_enabled {
                    raised.extend(error_streak);
                    raised.extend(cues.take());
                }
                loops.latch(&mut raised, progress_mutated);
                raised.retain(book::Raise::available);
                for raise in &raised {
                    if raise.route.primary == book::l_loops::CELL
                        || raise.route == book::x_execution::ERRORS
                    {
                        loop_facts.push(raise.clone());
                    }
                }
                if book_cues_enabled
                    && !raised.is_empty()
                    && history[last_tool_index].role == ChatRole::Tool
                {
                    let (looped, rest): (Vec<_>, Vec<_>) = raised
                        .iter()
                        .cloned()
                        .partition(|raise| raise.route.primary == book::l_loops::CELL);
                    let (voiced, riding): (Vec<_>, Vec<_>) = rest
                        .into_iter()
                        .partition(|raise| book::is_voiced(raise.route));
                    let mut shown = String::new();
                    if !riding.is_empty() {
                        let cells = book::warpath(registry.current_workspace(), &riding);
                        let message = &mut history[last_tool_index];
                        message.content = format!("{}\n{cells}", message.content).into();
                        shown.push_str(&cells);
                    }
                    let (warnings, guidance): (Vec<_>, Vec<_>) = voiced
                        .into_iter()
                        .partition(|raise| book::is_warning(raise.route));
                    for (group, warning) in [(&guidance, false), (&warnings, true)] {
                        if !group.is_empty() {
                            let turn =
                                book::advice_turn(registry.current_workspace(), group, warning);
                            history.push(ChatMsg::harness(turn.clone()));
                            shown.push_str(turn.lines().next().unwrap_or_default());
                        }
                    }
                    if !looped.is_empty() {
                        let cells = book::warpath(registry.current_workspace(), &looped);
                        let turn = format!("{}{}", book::l_loops::WARNING, loops.turn_cells(cells));
                        history.push(ChatMsg::harness(turn.clone()));
                        shown.push_str(&turn);
                    }
                    for raise in &raised {
                        crate::agent::harness::trajectory::note_escalation(
                            hop,
                            &raise.route.name(),
                        );
                        if let Some(kind) = book::legacy_kind(raise.route) {
                            crate::agent::harness::trajectory::note_escalation(hop, kind);
                        }
                    }
                    let _ = events.send(TurnEvent::Notice(format!(
                        "warpath {shown} · {}",
                        book::names(&raised)
                    )));
                }
                crate::agent::harness::trajectory::note_hop_stamps(
                    &raised.iter().map(|raise| raise.route).collect::<Vec<_>>(),
                );
                if let Some(note) = silence_note {
                    crate::agent::harness::trajectory::note_escalation(hop, "silent-repeat");
                    let _ = events.send(TurnEvent::Notice(note.clone()));
                    history.push(ChatMsg::harness(note));
                }
                if let Some(note) = sweep_note {
                    crate::agent::harness::trajectory::note_escalation(hop, "number-sweep");
                    let _ = events.send(TurnEvent::Notice(note.clone()));
                    history.push(ChatMsg::harness(note));
                }
            }
        }
    }
}

pub(crate) fn configured_turn_deadline_secs() -> usize {
    env_usize("ANGEL_TURN_DEADLINE_SECS", 0)
}

pub(crate) fn deadline_epoch_remaining_secs() -> Option<usize> {
    let epoch = std::env::var("ANGEL_DEADLINE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)?;
    let margin = std::env::var("ANGEL_DEADLINE_MARGIN_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(30);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let remaining = epoch.saturating_sub(now).saturating_sub(margin);
    Some(usize::try_from(remaining).unwrap_or(usize::MAX))
}

pub(crate) fn configured_turn_deadline_secs_for(competition: bool) -> usize {
    let base = if std::env::var_os("ANGEL_TURN_DEADLINE_SECS").is_some() {
        env_usize("ANGEL_TURN_DEADLINE_SECS", 0)
    } else if competition && std::env::var_os("ANGEL_COMPETITION_TURN_DEADLINE_SECS").is_some() {
        env_usize("ANGEL_COMPETITION_TURN_DEADLINE_SECS", 0)
    } else {
        0
    };
    match deadline_epoch_remaining_secs() {
        Some(rem) => {
            let cap = rem.max(1);
            if base == 0 { cap } else { base.min(cap) }
        }
        None => base,
    }
}

pub(crate) fn request_wall_secs_for(turn_budget: usize) -> usize {
    if turn_budget == 0 {
        return 0;
    }
    let Some(epoch) = std::env::var("ANGEL_DEADLINE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
    else {
        return turn_budget;
    };
    let drain_floor = std::env::var("ANGEL_DEADLINE_DRAIN_FLOOR_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(15);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hard_rem = usize::try_from(epoch.saturating_sub(now).saturating_sub(drain_floor))
        .unwrap_or(usize::MAX)
        .max(1);
    turn_budget.max(hard_rem)
}

fn last_user_task(history: &[ChatMsg]) -> String {
    history
        .iter()
        .rev()
        .find(|m| m.role == ChatRole::User)
        .map(|m| m.content.to_string())
        .unwrap_or_default()
}

fn apply_final_advisor(
    club: &dyn Club,
    registry: &ToolRegistry,
    history: &[ChatMsg],
    answer: String,
) -> String {
    if !crate::agent::advisor::final_enabled()
        || answer.trim().is_empty()
        || crate::agent::advisor::already_annotated(&answer)
    {
        return answer;
    }
    let task = last_user_task(history);
    registry.auxiliary.utility_entered("advisor");
    match crate::agent::advisor::review(club, registry.current_workspace(), &task, &answer) {
        Ok(reply) => {
            match crate::agent::advisor::annotate(&crate::agent::advisor::parse_verdict(&reply)) {
                Some(a) => format!("{answer}{a}"),
                None => answer,
            }
        }
        Err(_) => answer,
    }
}

fn warm_beside_first_request() {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        crate::agent::tools::build::release_pin_hashing();
        let _ = std::thread::Builder::new()
            .name("angel-first-dispatch-warm".into())
            .spawn(|| {
                let _ = is_error_result("ok");
            });
    });
}

struct PostWriteObservers<'a> {
    diagnostic_counters: &'a PostEditDiagnosticCounters,
    verdicts: &'a mut crate::knowledge::cut::TurnVerdicts,
    rollout_recorder: &'a mut RolloutRecorder,
    verification: &'a mut crate::knowledge::cut::PostWriteVerification,
}

/// Recover `str_replace` calls where the model omitted `"path"` after
/// repeatedly editing a single file in the same session: only fills `"path"`
/// when `"old"` matches uniquely (exact count == 1) in exactly one recently
fn is_unscoped_run_tests(call: &ToolCall) -> bool {
    if call.name != "run_tests" {
        return false;
    }
    call.args.as_object().is_none_or(|map| {
        !map.iter().any(|(k, v)| {
            matches!(k.as_str(), "args" | "filter" | "file" | "path" | "test")
                && match v {
                    Value::Null => false,
                    Value::String(s) => !s.trim().is_empty(),
                    Value::Array(arr) => !arr.is_empty(),
                    _ => true,
                }
        })
    })
}

fn post_write_settle_only(
    registry: &ToolRegistry,
    club: &dyn Club,
    call: &ToolCall,
    hop: usize,
    result: &str,
    observers: &mut PostWriteObservers<'_>,
) {
    if registry.external_evaluator_only
        || is_error_result(result)
        || result.starts_with("action capsule denied")
    {
        return;
    }
    let targets = crate::knowledge::cut::mutation_targets(&call.name, &call.args)
        .into_iter()
        .map(|target| {
            crate::agent::harness::launch_relative_in_workspace(
                registry.current_workspace(),
                Path::new(&target),
            )
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(target)
        })
        .collect::<Vec<_>>();
    let mut seen = std::collections::HashSet::new();
    for target in targets {
        if !seen.insert(target.clone()) {
            continue;
        }
        if let crate::knowledge::cut::Verify::Run(plan) =
            crate::knowledge::cut::resolve_verify(registry.current_workspace(), &[target.clone()])
        {
            observers.verdicts.invalidate(&plan);
        }
        crate::knowledge::cut::settle(
            &call.name,
            &[target],
            hop,
            &club.resolved_route_identity(),
            None,
        );
    }
}

/// edited workspace file.
fn infer_missing_str_replace_paths(
    calls: &mut [ToolCall],
    history: &[ChatMsg],
    workspace: &Path,
) -> bool {
    let needs_inference = calls.iter().any(|call| {
        call.name == "str_replace"
            && call
                .args
                .get("path")
                .and_then(Value::as_str)
                .is_none_or(|p| p.trim().is_empty())
            && call
                .args
                .get("old")
                .and_then(Value::as_str)
                .is_some_and(|old| !old.is_empty())
    });
    if !needs_inference {
        return false;
    }
    let mut candidates: Vec<String> = Vec::new();
    // Same-batch mutations earlier in `calls` are highest-signal candidates.
    for prior in calls.iter() {
        crate::knowledge::cut::for_each_mutation_target_path(&prior.name, &prior.args, |path| {
            if !candidates.iter().any(|c| c == path) {
                candidates.push(path.to_owned());
            }
            candidates.len() >= 8
        });
        if candidates.len() >= 8 {
            break;
        }
    }
    for msg in history.iter().rev() {
        if msg.role != ChatRole::Assistant || candidates.len() >= 8 {
            continue;
        }
        for prior in msg.tool_calls.iter().rev() {
            crate::knowledge::cut::for_each_mutation_target_path(
                &prior.name,
                &prior.args,
                |path| {
                    if !candidates.iter().any(|c| c == path) {
                        candidates.push(path.to_owned());
                    }
                    candidates.len() >= 8
                },
            );
            if candidates.len() >= 8 {
                break;
            }
        }
    }
    if candidates.len() < 8 {
        for msg in history.iter().rev() {
            if msg.role != ChatRole::Assistant || candidates.len() >= 8 {
                continue;
            }
            for prior in msg.tool_calls.iter().rev() {
                if prior.name == "read_file"
                    && let Some(path) = prior
                        .args
                        .get("path")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                    && !candidates.iter().any(|c| c == path)
                {
                    candidates.push(path.to_owned());
                    if candidates.len() >= 8 {
                        break;
                    }
                }
            }
        }
    }
    if candidates.is_empty() {
        return false;
    }
    let mut loaded: Vec<(String, String)> = Vec::new();
    for rel in candidates {
        match crate::agent::harness::confined_read_limited(workspace, Path::new(&rel), 256 * 1024) {
            Ok(Some(bytes)) => {
                if let Ok(text) = String::from_utf8(bytes) {
                    loaded.push((rel, text));
                }
            }
            // Fail closed if any candidate exceeded the 256 KiB cap: dropping it
            // could create a false-unique match on a smaller file.
            Ok(None) => return false,
            Err(_) => continue,
        }
    }
    let mut inferred_any = false;
    for call in calls.iter_mut() {
        if call.name != "str_replace" {
            continue;
        }
        let missing_path = call
            .args
            .get("path")
            .and_then(Value::as_str)
            .is_none_or(|p| p.trim().is_empty());
        if !missing_path {
            continue;
        }
        let Some(old) = call
            .args
            .get("old")
            .and_then(Value::as_str)
            .filter(|old| !old.is_empty())
        else {
            continue;
        };
        let mut matched: Option<&str> = None;
        let mut ambiguous = false;
        for (rel, text) in &loaded {
            let count = text.matches(old).count();
            if count == 1 {
                if matched.is_some() {
                    ambiguous = true;
                    break;
                }
                matched = Some(rel.as_str());
            } else if count > 1 {
                ambiguous = true;
                break;
            }
        }
        if !ambiguous
            && let Some(path) = matched
            && let Some(obj) = call.args.as_object_mut()
        {
            obj.insert("path".to_string(), Value::String(path.to_string()));
            inferred_any = true;
        }
    }
    inferred_any
}

fn post_write_verdict(
    registry: &ToolRegistry,
    club: &dyn Club,
    call: &ToolCall,
    hop: usize,
    result: String,
    observers: &mut PostWriteObservers<'_>,
    cancel: &AtomicBool,
) -> (String, Option<book::Raise>) {
    if registry.external_evaluator_only {
        return (result, None);
    }
    if is_error_result(&result) || result.starts_with("action capsule denied") {
        return (result, None);
    }
    let targets = crate::knowledge::cut::mutation_targets(&call.name, &call.args)
        .into_iter()
        .map(|target| {
            crate::agent::harness::launch_relative_in_workspace(
                registry.current_workspace(),
                Path::new(&target),
            )
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(target)
        })
        .collect::<Vec<_>>();
    if targets.is_empty() {
        return (result, None);
    }
    let receipt_len = result.len();
    let result = maybe_lsp_postcheck(
        registry,
        observers.diagnostic_counters.enabled,
        &targets,
        result,
        observers.diagnostic_counters,
    );
    let mut notes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for target in targets {
        if !seen.insert(target.clone()) {
            continue;
        }
        let receipt = observers.verification.check(
            registry.current_workspace(),
            &target,
            cancel,
            observers.verdicts,
        );
        let machine_json = receipt.as_ref().map(|receipt| receipt.to_json());
        crate::knowledge::cut::settle(
            &call.name,
            &[target],
            hop,
            &club.resolved_route_identity(),
            machine_json.as_ref(),
        );
        if let Some(receipt) = receipt {
            if !receipt.shared
                && let Some(evidence) = machine_json.as_ref()
            {
                observers.rollout_recorder.observe_cut_machine(evidence);
            }
            if let Some(note) = receipt.machine.inline_note()
                && !notes.contains(&note)
            {
                notes.push(note);
            }
        }
    }
    let lsp = result[receipt_len..].trim().to_string();
    let mut data = Vec::new();
    if !lsp.is_empty() {
        data.push(lsp);
    }
    data.extend(notes.iter().cloned());
    if data.is_empty() {
        return (result, None);
    }
    let result = if notes.is_empty() {
        result
    } else {
        format!("{result}\n\n{}", notes.join("\n\n"))
    };
    let raise = book::Raise::new(book::v_verification::POST_WRITE, data.join("\n\n"));
    (result, Some(raise))
}

fn finish_post_write_verification(
    registry: &ToolRegistry,
    club: &dyn Club,
    hop: usize,
    verification: &mut crate::knowledge::cut::PostWriteVerification,
    verdicts: &mut crate::knowledge::cut::TurnVerdicts,
    rollout_recorder: &mut RolloutRecorder,
    cancel: &AtomicBool,
) -> Vec<String> {
    if registry.external_evaluator_only {
        return Vec::new();
    }
    verification
        .finish(registry.current_workspace(), cancel, verdicts)
        .into_iter()
        .filter_map(|receipt| {
            let evidence = receipt.to_json();
            rollout_recorder.observe_cut_machine(&evidence);
            crate::knowledge::cut::record_final_verification(
                registry.current_workspace(),
                hop,
                &club.resolved_route_identity(),
                &receipt,
            );
            receipt.machine.inline_note().or_else(|| {
                (!receipt.machine.passed()).then(|| {
                    format!(
                        "[final post-write verification unverified: {}]",
                        evidence.get("skipped").unwrap_or(&serde_json::Value::Null)
                    )
                })
            })
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct PostEditDiagnosticCounters {
    pub(crate) enabled: bool,
    pub(crate) attempts: std::cell::Cell<usize>,
    pub(crate) findings: std::cell::Cell<usize>,
    pub(crate) failures: std::cell::Cell<usize>,
    pub(crate) paths_skipped: std::cell::Cell<usize>,
    pub(crate) output_bytes: std::cell::Cell<u64>,
    pub(crate) elapsed_ms: std::cell::Cell<u64>,
}

fn diagnostic_error_lines(diagnostics: &str) -> Vec<&str> {
    diagnostics
        .lines()
        .filter(|line| line.trim_start().starts_with("error "))
        .collect()
}

fn cap_post_edit_diagnostics(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    const MARKER: &str = "\n…[post-edit diagnostics truncated]";
    let keep = max_bytes.saturating_sub(MARKER.len());
    let mut end = keep.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let marker = if MARKER.len() <= max_bytes {
        MARKER
    } else {
        ""
    };
    format!("{}{marker}", &text[..end])
}

pub(crate) fn maybe_lsp_postcheck(
    registry: &ToolRegistry,
    enabled: bool,
    targets: &[String],
    result: String,
    counters: &PostEditDiagnosticCounters,
) -> String {
    if !enabled
        || is_error_result(&result)
        || result.starts_with("action capsule denied")
        || targets.is_empty()
    {
        return result;
    }

    let max_paths = env_usize("ANGEL_POST_EDIT_DIAGNOSTIC_MAX_PATHS", 4).min(8);
    let timeout_ms = env_usize("ANGEL_POST_EDIT_DIAGNOSTIC_TIMEOUT_MS", 1_500).clamp(50, 5_000);
    let max_bytes =
        env_usize("ANGEL_POST_EDIT_DIAGNOSTIC_MAX_BYTES", 8 * 1024).clamp(512, 32 * 1024);
    let mut paths: Vec<&str> = targets.iter().map(String::as_str).collect();
    paths.sort_unstable();
    paths.dedup();
    if paths.len() > max_paths {
        counters.paths_skipped.set(
            counters
                .paths_skipped
                .get()
                .saturating_add(paths.len() - max_paths),
        );
        paths.truncate(max_paths);
    }

    let mut blocks = Vec::new();
    for path in paths {
        counters
            .attempts
            .set(counters.attempts.get().saturating_add(1));
        let started = Instant::now();
        let diagnostic = registry.dispatch(
            "lsp_diagnostics",
            &serde_json::json!({
                "path": path,
                "_warm_only": true,
                "_deadline_ms": timeout_ms,
            }),
        );
        counters.elapsed_ms.set(
            counters
                .elapsed_ms
                .get()
                .saturating_add(started.elapsed().as_millis() as u64),
        );
        match diagnostic {
            Ok(diagnostics) => {
                let errors = diagnostic_error_lines(&diagnostics);
                if errors.is_empty() {
                    if diagnostics.contains("no diagnostics within") {
                        counters
                            .failures
                            .set(counters.failures.get().saturating_add(1));
                    }
                    continue;
                }
                counters
                    .findings
                    .set(counters.findings.get().saturating_add(errors.len()));
                blocks.push(format!(
                    "{path}: {} error(s)\n{}",
                    errors.len(),
                    errors.join("\n")
                ));
            }
            Err(_) => counters
                .failures
                .set(counters.failures.get().saturating_add(1)),
        }
    }
    if blocks.is_empty() {
        return result;
    }
    let diagnostic = cap_post_edit_diagnostics(blocks.join("\n\n"), max_bytes);
    counters.output_bytes.set(
        counters
            .output_bytes
            .get()
            .saturating_add(diagnostic.len() as u64),
    );
    format!("{result}\n\n{diagnostic}")
}

const COMP_CLOSEOUT_MAX_BLOCKS: usize = 3;

/// In competition / `--comp` runs, prevent a turn from ending prematurely on a
/// handoff/surrender memo or mid-candidate unverified workspace edit (which
/// would cause `loop_ctl` to wipe live reasoning context and restart cold).
pub(crate) fn headless_deferral_block_reason(answer: &str) -> Option<&'static str> {
    let lower = answer.to_ascii_lowercase();
    let defer_cues = [
        "provide the ",
        "please provide ",
        "please share ",
        "please supply ",
        "didn't create ",
        "didn\u{2019}t create ",
        "did not create ",
        "unable to proceed without",
        "cannot proceed without",
        "can't proceed without",
        "let me know if you want me to",
        "let me know which ",
    ];
    if defer_cues.iter().any(|cue| lower.contains(cue)) {
        return Some(
            "assistant deferred to an absent user instead of completing the task autonomously",
        );
    }
    None
}

pub(crate) fn competition_closeout_block_reason(
    answer: &str,
    mutated: bool,
    verification_outstanding: bool,
) -> Option<&'static str> {
    let lower = answer.to_ascii_lowercase();
    let surrender_handoff = (lower.contains("handoff")
        && (lower.contains("wrote the")
            || lower.contains("handoff.md")
            || lower.contains("next iteration")
            || lower.contains("remaining work")))
        || lower.contains("did not launch another build")
        || lower.contains("did not launch a build")
        || lower.contains("no build or submission")
        || lower.contains("no verifier score, no upload")
        || lower.contains("remaining work is to")
        || lower.contains("left for the next iteration")
        || lower.contains("handing off");
    if surrender_handoff {
        return Some(
            "premature handoff/surrender reply without closing, verifying, or submitting the candidate",
        );
    }
    if mutated && verification_outstanding {
        return Some(
            "workspace files were edited this turn with unverified changes still open on disk",
        );
    }
    None
}

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/turn__mod__tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/turn__mod__mutation_tests.rs"]
mod mutation_tests;
