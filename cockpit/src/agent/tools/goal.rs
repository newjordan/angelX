//! Agent-facing goal tool — the model's controlled entry point to the same
//! durable, structured objective store the operator's `/goal` verb drives
//! ([`crate::drive::goal`]). A goal the agent sets is re-injected into subsequent
//! non-casual turns (see `App::goal_context_block`), so the session keeps
//! steering toward it.
//!
//! Live loop requests go through the cockpit controller, never a workspace command file.

use crate::agent::club::ToolDef;
use crate::agent::harness::Tool;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(crate) struct GoalTool {
    workspace: PathBuf,
    control: Option<Control>,
}

impl GoalTool {
    pub(crate) fn live(workspace: &Path, control: Control) -> Self {
        Self {
            workspace: workspace.to_owned(),
            control: Some(control),
        }
    }

    #[cfg(test)]
    pub(crate) fn new(workspace: &Path) -> Self {
        Self {
            workspace: workspace.to_path_buf(),
            control: None,
        }
    }
}

impl Tool for GoalTool {
    fn name(&self) -> &str {
        "goal"
    }

    fn def(&self) -> ToolDef {
        crate::agent::harness::core_catalog::baseline_def("goal")
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        match args["action"].as_str().unwrap_or("show") {
            "show" => match crate::drive::goal::load_for(&self.workspace) {
                Some(goal) => Ok(format_goal(&goal)),
                None => Ok("(no goal set)".to_string()),
            },
            action @ ("set" | "update") => {
                let mut goal = if action == "update" {
                    crate::drive::goal::load_for(&self.workspace).ok_or("no goal to update")?
                } else {
                    crate::drive::goal::Goal::new("")
                };
                if action == "set" || args.get("text").is_some() {
                    let text = args["text"]
                        .as_str()
                        .ok_or("missing 'text' for goal")?
                        .trim();
                    if text.is_empty() {
                        return Err("'text' must not be empty".into());
                    }
                    goal.text = text.to_owned();
                }
                if let Some(value) = args.get("accept_cmd") {
                    let cmd = value.as_str().ok_or("expected command string")?.trim();
                    goal.accept_cmd = (!cmd.is_empty()).then(|| cmd.to_owned());
                }
                if let Some(value) = args.get("criteria") {
                    goal.acceptance = value
                        .as_array()
                        .ok_or("expected criteria array")?
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(str::trim)
                                .ok_or("expected criterion string")
                        })
                        .collect::<Result<Vec<_>, _>>()?
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                goal.updated_ms = crate::drive::goal::session_clock_ms();
                crate::drive::goal::save_for(&mut goal, &self.workspace)?;
                Ok(format!(
                    "goal {action} → {} (live verifier pin unchanged)",
                    goal.text
                ))
            }
            "start" | "status" | "reload" | "retarget" | "pause" | "resume" | "stop" => self
                .control
                .as_ref()
                .ok_or("no live cockpit")?
                .request(&self.workspace, args),
            "clear" => {
                crate::drive::goal::clear_for(&self.workspace)?;
                Ok("goal cleared".to_string())
            }
            other => Err(format!("unknown action {other:?}")),
        }
    }
}

fn format_goal(goal: &crate::drive::goal::Goal) -> String {
    use crate::agent::harness::book::r_relentless as book;
    let mut out = String::new();
    out.push_str(&format!(
        "{} status={:?} {}\n",
        book::GOAL_SHOW.cells(),
        goal.status,
        goal.text.trim()
    ));
    if !goal.acceptance.is_empty() {
        out.push_str(&book::GOAL_CRITERIA.cells());
        out.push('\n');
        for criterion in &goal.acceptance {
            out.push_str(&format!("- {criterion}\n"));
        }
    }
    if let Some(command) = &goal.accept_cmd {
        out.push_str(&format!("{} {command}\n", book::GOAL_CHECK.cells()));
    }
    if goal.rounds > 0 || goal.max_rounds.is_some() {
        match goal.max_rounds {
            Some(cap) => out.push_str(&format!(
                "{} rounds={}/{cap}\n",
                book::GOAL_ROUND.cells(),
                goal.rounds
            )),
            None => out.push_str(&format!(
                "{} rounds={}\n",
                book::GOAL_ROUND.cells(),
                goal.rounds
            )),
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/goal__tests.rs"]
mod tests;

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

// One rendezvous per registry. Only App owns the scheduler. A timed-out
// request must not start a loop later when an unattended registry is reused.
type Reply = Result<String, String>;
struct Request {
    workspace: PathBuf,
    args: Value,
    reply: Arc<mpsc::Sender<Reply>>,
}
#[derive(Clone, Default)]
pub(crate) struct Control(Arc<Mutex<Option<Request>>>);

impl Control {
    fn request(&self, workspace: &Path, args: &Value) -> Reply {
        let (tx, rx) = mpsc::channel();
        let tx = Arc::new(tx);
        {
            let mut slot = self.0.lock().unwrap();
            if slot.is_some() {
                return Err("another loop control is pending".into());
            }
            *slot = Some(Request {
                workspace: workspace.to_owned(),
                args: args.clone(),
                reply: tx.clone(),
            });
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(result) => result,
            Err(_) => {
                let mut slot = self.0.lock().unwrap();
                if slot.as_ref().is_some_and(|r| Arc::ptr_eq(&r.reply, &tx)) {
                    *slot = None;
                    return Err("no responsive cockpit; request withdrawn".into());
                }
                Err("cockpit already handling request; check status".into())
            }
        }
    }
}

impl crate::App {
    pub(crate) fn advance_goal_control(&mut self) {
        let request = self.tools.goal_control.0.lock().unwrap().take();
        if let Some(req) = request {
            let result = if req.workspace != self.tools.current_workspace()
                || self.exit_request.is_some()
                || self.thinking.as_ref().is_some_and(|t| t.is_draining())
            {
                Err("cockpit workspace changed or closing".into())
            } else {
                self.agent_loop_command(&req.args)
            };
            let _ = req.reply.send(result);
        }
    }
}

impl crate::App {
    fn agent_loop_command(&mut self, args: &Value) -> Reply {
        use crate::drive::loop_ctl::{LoopStatus, parse_loop_start_options, save};
        let action = args["action"].as_str().ok_or("missing action")?;
        self.refresh_goal_from_disk();
        if action == "status" {
            return Ok(self.loop_command(Some("status".into())));
        }
        if self.loop_ctl.self_edit
            && (self.loop_active() || self.loop_ctl.status == LoopStatus::Paused)
        {
            return Err("self-edit runs require /self controls".into());
        }
        let active_goal = self
            .goal
            .as_ref()
            .is_some_and(|g| g.can_continue() && !g.text.trim().is_empty());
        let task = args["text"].as_str().unwrap_or_default().trim();
        match action {
            "start" => {
                if self.loop_active() || self.loop_ctl.status == LoopStatus::Paused {
                    return Err("loop exists; retarget, resume or stop it first".into());
                }
                if task.is_empty() && !active_goal {
                    return Err("provide text or set an active goal first".into());
                }
                if parse_loop_start_options(task).1.is_some() {
                    return Err("use max_iters, not inline loop options".into());
                }
                let cap = match args.get("max_iters") {
                    None => 10,
                    Some(n) => n
                        .as_u64()
                        .filter(|n| (1..=1000).contains(n))
                        .ok_or("max_iters must be 1..1000")?,
                };
                if task.is_empty() {
                    self.goal_armed_since_ms = 0;
                }
                Ok(self.loop_start_immediate(format!("iters={cap} {task}"), 0, false, false))
            }
            "reload" | "retarget" => {
                if action == "reload" {
                    if !active_goal {
                        return Err("no active goal to reload".into());
                    }
                    self.goal_armed_since_ms = 0;
                } else if task.is_empty() {
                    return Err("retarget requires text".into());
                }
                if self.loop_active() || self.loop_ctl.status == LoopStatus::Paused {
                    self.loop_ctl.task = if action == "reload" {
                        String::new()
                    } else {
                        task.to_owned()
                    };
                    save(&self.loop_ctl);
                    Ok(format!(
                        "next iteration → {} (caps and verifier pin unchanged)",
                        self.loop_task_text()
                    ))
                } else if action == "reload" {
                    Ok("goal reloaded; no live loop".into())
                } else {
                    Err("no live loop to retarget".into())
                }
            }
            "pause" if !self.loop_active() => Err("no running loop".into()),
            "stop" if !self.loop_active() && self.loop_ctl.status != LoopStatus::Paused => {
                Err("no live loop".into())
            }
            "pause" | "resume" | "stop" => Ok(self.loop_command(Some(action.to_owned()))),
            _ => Err("unknown loop control".into()),
        }
    }
}
