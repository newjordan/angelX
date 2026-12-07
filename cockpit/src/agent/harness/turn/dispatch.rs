use super::*;
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_parallel_segment(
    registry: &ToolRegistry,
    hooks: &Hooks,
    calls: &[ToolCall],
    index_offset: usize,
    hop: usize,
    deny_actions: bool,
    events: &mpsc::Sender<TurnEvent>,
    cancel: &AtomicBool,
    action_batch: Option<&ActionBatch>,
    sandbox_receipts: &std::sync::Mutex<Vec<Option<serde_json::Value>>>,
) -> Vec<(String, Option<Duration>, ToolOutcome)> {
    let _budget_scope = DescendantBudgetScope::enter_root();
    let descendant_budget = current_descendant_budget()
        .expect("parallel dispatch always runs inside a descendant budget scope");
    let formation_budget = crate::agent::harness::formation_budget::current();
    let formation_role = crate::agent::harness::formation_budget::role();
    let request_wall_deadline = crate::agent::harness::formation_budget::request_wall_remaining()
        .map(|remaining| Instant::now() + remaining);
    let subcall_depth = crate::agent::harness::lane::subcall_depth();
    std::thread::scope(|scope| {
        let handles = calls
            .iter()
            .enumerate()
            .map(|(local_index, call)| {
                let ev = events.clone();
                let event_call = call.clone();
                let thread_budget = descendant_budget.clone();
                let thread_formation_budget = formation_budget.clone();
                let thread_role = formation_role.clone();
                let http_context = crate::agent::tools::http_transport::context();
                let live_model = crate::agent::harness::run_identity::live_model();
                let live_turn = crate::agent::harness::run_identity::live_turn();
                let book_catalog = crate::agent::harness::book::catalog::current();
                let handle = scope.spawn(move || {
                    let _book_catalog =
                        book_catalog.map(crate::agent::harness::book::catalog::enter);
                    let _model =
                        crate::agent::harness::run_identity::LiveModelScope::enter(live_model);
                    let _turn =
                        crate::agent::harness::run_identity::LiveTurnScope::enter(live_turn);
                    let _descendant_budget = DescendantBudgetScope::inherit(thread_budget);
                    let _formation_budget =
                        crate::agent::harness::formation_budget::enter(thread_formation_budget);
                    let _formation_role =
                        crate::agent::harness::formation_budget::enter_role(&thread_role);
                    let _request_wall = request_wall_deadline
                        .map(crate::agent::harness::formation_budget::RequestWallScope::enter);
                    let _subcall_depth =
                        crate::agent::harness::lane::SubcallDepthGuard::inherit(subcall_depth);
                    crate::agent::harness::exec::set_sandbox_receipt(None);
                    let _ = ev.send(TurnEvent::ToolCall {
                        id: ToolEventId(call.id.clone()),
                        name: call.name.clone(),
                        args_summary: summarize_args(&call.args),
                    });
                    crate::agent::tools::graph::emit_requested(
                        &ev,
                        &ToolEventId(call.id.clone()),
                        &call.name,
                        &call.args,
                    );
                    let preview =
                        action_batch.and_then(|batch| batch.contains(index_offset + local_index));
                    let denied_this = deny_actions && preview.is_some();
                    let mut dispatch_elapsed = None;
                    let mut escalations: Vec<&'static str> = Vec::new();
                    let result = if denied_this {
                        format!(
                            "action capsule denied — {} not executed",
                            preview.expect("checked is_some").tool
                        )
                    } else {
                        let started = Instant::now();
                        let outer_id = ToolEventId(call.id.clone());
                        crate::agent::harness::exec::take_tool_idle_escalation();
                        crate::agent::harness::exec::take_watchdog_release();
                        let mut result = crate::agent::tools::http_transport::with_context(
                            http_context,
                            || {
                                dispatch_with_hooks_events_cancel(
                                    registry,
                                    hooks,
                                    &call.name,
                                    &call.args,
                                    Some((&outer_id, &ev)),
                                    Some(cancel),
                                )
                            },
                        );
                        if crate::agent::harness::exec::take_tool_idle_escalation() {
                            escalations.push("tool_idle");
                            let _ = ev.send(TurnEvent::Notice(
                                "tool_idle: silent tool failed; child tree termination requested; turn continues"
                                    .into(),
                            ));
                            result = format!(
                                "tool error: tool_idle: silence limit reached; child tree termination requested\n{result}\n{}",
                                crate::agent::harness::book::p_processes::TOOL_IDLE.cells()
                            );
                        }
                        match crate::agent::harness::exec::take_watchdog_release() {
                            Some(crate::agent::harness::exec::Release::Stop) => {
                                escalations.push("loop_watchdog");
                                let _ = ev.send(TurnEvent::Notice(
                                    "loop watchdog: the call the turn was wedged on was stopped; turn continues"
                                        .into(),
                                ));
                                result = format!(
                                    "tool error: loop watchdog: the harness saw no progress on this call and stopped it\n{result}\n{}",
                                    crate::agent::harness::book::st_connected::WATCHDOG_STOP.cells()
                                );
                            }
                            Some(crate::agent::harness::exec::Release::HandOff) => {
                                escalations.push("loop_watchdog");
                                let _ = ev.send(TurnEvent::Notice(
                                    "loop watchdog: the call the turn was wedged on was handed to the background; turn continues"
                                        .into(),
                                ));
                            }
                            None => {}
                        }
                        dispatch_elapsed = Some(started.elapsed());
                        result
                    };
                    if let Some((preview, elapsed)) = preview.zip(dispatch_elapsed) {
                        let _ = ev.send(TurnEvent::Notice(
                            preview.receipt(&result, elapsed.as_millis()),
                        ));
                    }
                    let outcome = registry.executed_outcome(call, &result, denied_this);
                    crate::agent::tools::graph::emit_returned(
                        &ev,
                        &ToolEventId(call.id.clone()),
                        &call.name,
                        &result,
                        outcome,
                    );
                    let _ = ev.send(TurnEvent::ToolResult {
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
                        let _ = ev.send(TurnEvent::Media { kind, label, url });
                    }
                    sandbox_receipts.lock().unwrap()[index_offset + local_index] =
                        crate::agent::harness::exec::sandbox_receipt();
                    (result, dispatch_elapsed, outcome, escalations)
                });
                (event_call, handle)
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|(call, handle)| {
                let (result, elapsed, outcome, escalations) = handle.join().unwrap_or_else(|_| {
                    let result = "tool error: worker panicked".to_string();
                    let outcome = ToolOutcome {
                        execution: ExecutionOutcome::Panicked,
                        verification: if is_verification_call(&call) {
                            VerificationOutcome::Failed
                        } else {
                            VerificationOutcome::NotApplicable
                        },
                    };
                    let _ = events.send(TurnEvent::ToolResult {
                        id: ToolEventId(call.id.clone()),
                        name: call.name.clone(),
                        summary: result.clone(),
                        outcome,
                    });
                    (result, None, outcome, Vec::new())
                });
                for kind in escalations {
                    trajectory::note_escalation(hop, kind);
                }
                (result, elapsed, outcome)
            })
            .collect()
    })
}

fn historical_tool_ids(history: &[ChatMsg]) -> impl Iterator<Item = &str> {
    history.iter().flat_map(|message| {
        message
            .tool_calls
            .iter()
            .map(|call| call.id.as_str())
            .chain(message.tool_call_id.as_deref())
            .filter(|id| !id.trim().is_empty())
    })
}

fn history_reuses_tool_id(history: &[ChatMsg], id: &str) -> bool {
    historical_tool_ids(history).any(|prior| prior == id)
}

fn history_reuses_any_tool_id(history: &[ChatMsg], ids: &std::collections::HashSet<&str>) -> bool {
    historical_tool_ids(history).any(|prior| ids.contains(prior))
}

pub(crate) fn tool_call_ids_need_repair(calls: &[ToolCall], history: &[ChatMsg]) -> bool {
    if calls.is_empty() {
        return false;
    }
    if calls.len() == 1 {
        let id = calls[0].id.as_str();
        return id.trim().is_empty() || history_reuses_tool_id(history, id);
    }
    let mut seen = std::collections::HashSet::<&str>::with_capacity(calls.len());
    for call in calls {
        if call.id.trim().is_empty() || !seen.insert(call.id.as_str()) {
            return true;
        }
    }
    history_reuses_any_tool_id(history, &seen)
}

pub(crate) fn normalize_tool_call_ids(
    calls: &mut [ToolCall],
    history: &[ChatMsg],
    hop: usize,
) -> usize {
    if !tool_call_ids_need_repair(calls, history) {
        return 0;
    }
    let mut reserved = std::collections::HashSet::<String>::new();
    reserved.extend(historical_tool_ids(history).map(str::to_owned));

    let historical = reserved.clone();
    let mut batch_counts = std::collections::HashMap::<String, usize>::new();
    for call in calls.iter() {
        if !call.id.trim().is_empty() {
            *batch_counts.entry(call.id.clone()).or_default() += 1;
            reserved.insert(call.id.clone());
        }
    }

    let mut repaired = 0usize;
    for (index, call) in calls.iter_mut().enumerate() {
        let invalid = call.id.trim().is_empty()
            || batch_counts.get(&call.id).copied().unwrap_or_default() > 1
            || historical.contains(&call.id);
        if !invalid {
            continue;
        }

        let base = format!("angel_h{hop}_call_{index}");
        let mut candidate = base.clone();
        let mut collision = 0usize;
        while reserved.contains(&candidate) {
            collision = collision.saturating_add(1);
            candidate = format!("{base}_{collision}");
        }
        reserved.insert(candidate.clone());
        call.id = candidate;
        repaired = repaired.saturating_add(1);
    }
    repaired
}
