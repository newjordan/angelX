//! `proc_run` / `proc_status` / `proc_stop` — cockpit-owned background jobs.
//!
//! Jobs keep running across tool hops, with bounded rotating logs and durable
//! running/terminal receipts. Successful answers release jobs to the cockpit;
//! cancellation/failure stops that turn's jobs, and cockpit exit stops all jobs.
//! The helper subreaper contains detached descendants.
//! Historical receipts remain project-bound and starttime-checked for adoption;
//! a vanished process has an unknown exit and is never a successful tool result.

use crate::agent::club::ToolDef;
use crate::agent::harness::{Tool, ToolRegistry, env_flag, truncate_to_char_boundary};
use crate::agent::sandbox::process_owner::{Child, OwnedCommandExt};
use crate::agent::sandbox::{self, SandboxPolicy};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdout, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct ProcEntry {
    owner: usize,
    cancelled: bool,
    kill: Option<sandbox::process_owner::KillReceipt>,
    project_root: PathBuf,
    project_key: String,
    name: String,
    command: String,
    pid: u32,
    log: PathBuf,
    started: Instant,
    child: JobChild,
    exit: Option<JobExit>,
    completion_reported: bool,
    submit_context: Option<SubmissionContext>,
    log_pumps: Vec<std::thread::JoinHandle<()>>,
    pending_completion: Option<ProcCompletion>,
    notification_workspace: PathBuf,
    log_warning: Arc<Mutex<Option<String>>>,
    receipt: Option<PathBuf>,
    confinement: String,
    last_read_offset: Option<u64>,
    exit_observed: bool,
}

enum JobChild {
    Spawned(Child),
    HandedOff {
        exit: std::sync::mpsc::Receiver<std::io::Result<std::process::ExitStatus>>,
        status: Option<std::process::ExitStatus>,
    },
}

impl JobChild {
    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            Self::Spawned(child) => child.try_wait(),
            Self::HandedOff { exit, status } => {
                if status.is_none() {
                    match exit.try_recv() {
                        Ok(result) => *status = Some(result?),
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            return Err(std::io::Error::other("hand-off waiter is gone"));
                        }
                    }
                }
                Ok(*status)
            }
        }
    }

    #[cfg(test)]
    fn kill(&mut self) -> std::io::Result<()> {
        match self {
            Self::Spawned(child) => child.kill(),
            Self::HandedOff { .. } => Ok(()),
        }
    }

    fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        match self {
            Self::Spawned(child) => child.wait(),
            Self::HandedOff { exit, status } => {
                if let Some(status) = status {
                    return Ok(*status);
                }
                let result = exit
                    .recv()
                    .map_err(|_| std::io::Error::other("hand-off waiter is gone"))??;
                *status = Some(result);
                Ok(result)
            }
        }
    }
}

struct SubmissionContext {
    workspace: PathBuf,
    model: Option<String>,
    turn: Option<String>,
    output: Arc<Mutex<crate::agent::tools::submit_identity::DispatchCapture>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum JobExit {
    Exited(i32),
    Signaled(i32),
    WaitFailed(String),
    Stopped { code: Option<i32>, escalated: bool },
}

struct JobOutcome {
    status: &'static str,
    ok: bool,
    verification: &'static str,
}

fn is_clean_label(label: &str) -> bool {
    label == "exited 0"
}

impl JobExit {
    fn observed(status: std::process::ExitStatus) -> Self {
        use std::os::unix::process::ExitStatusExt;
        match status.code() {
            Some(code) => Self::Exited(code),
            None => Self::Signaled(status.signal().unwrap_or(0)),
        }
    }

    fn stopped(status: Option<std::process::ExitStatus>, escalated: bool) -> Self {
        Self::Stopped {
            code: status.and_then(|status| status.code()),
            escalated,
        }
    }

    fn code(&self) -> Option<i32> {
        match self {
            Self::Exited(code) => Some(*code),
            Self::Stopped { code, .. } => *code,
            Self::Signaled(_) | Self::WaitFailed(_) => None,
        }
    }

    fn is_clean(&self) -> bool {
        matches!(self, Self::Exited(0))
    }

    fn outcome(&self, cancelled: bool) -> JobOutcome {
        let cancelled = cancelled || matches!(self, Self::Stopped { .. });
        let exited_zero = self.code() == Some(0);
        JobOutcome {
            status: if cancelled {
                "Cancelled"
            } else if exited_zero {
                "Exited"
            } else {
                "Failed"
            },
            ok: exited_zero && !cancelled,
            verification: if cancelled || exited_zero {
                "Inconclusive"
            } else {
                "Failed"
            },
        }
    }
}

impl std::fmt::Display for JobExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exited(code) => write!(f, "exited {code}"),
            Self::Signaled(signal) => write!(f, "signal-killed (signal {signal})"),
            Self::WaitFailed(error) => write!(f, "wait error: {error}; exit unknown"),
            Self::Stopped {
                code: Some(code), ..
            } => write!(f, "stopped (exit {code} after SIGTERM)"),
            Self::Stopped {
                escalated: true, ..
            } => f.write_str("killed (SIGKILL after grace)"),
            Self::Stopped { .. } => f.write_str("stopped (SIGTERM)"),
        }
    }
}

impl ProcEntry {
    fn poll(&mut self) -> Option<&JobExit> {
        if self.exit.is_none() {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    use std::os::unix::process::ExitStatusExt;
                    if let Some(signal) = status.signal() {
                        self.kill.get_or_insert_with(|| {
                            sandbox::process_owner::KillReceipt::new(
                                Some(signal),
                                "signal_death",
                                "unknown_external",
                            )
                        });
                    }
                    self.exit = Some(JobExit::observed(status));
                }
                Ok(None) => {}
                Err(e) => self.exit = Some(JobExit::WaitFailed(e.to_string())),
            }
        }
        self.exit.as_ref()
    }

    fn state(&mut self) -> String {
        self.poll()
            .map_or_else(|| "running".to_string(), ToString::to_string)
    }

    fn exit_code(&self) -> Option<i32> {
        self.exit.as_ref().and_then(JobExit::code)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ProcCompletion {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) state: String,
    pub(crate) exit_code: Option<i32>,
    pub(crate) log: PathBuf,
    pub(crate) receipt: Option<PathBuf>,
    pub(crate) persistence_error: Option<String>,
}

impl ProcCompletion {
    pub(crate) fn task_message(&self) -> String {
        let warning = if self.persistence_error.is_some() {
            "; terminal receipt persistence failed"
        } else {
            ""
        };
        format!(
            "background process [{}] {} {}{warning}. Inspect proc_status id={} for captured output. \
             Process exit is not benchmark acceptance or a verified solve.",
            self.id, self.name, self.state, self.id
        )
    }

    pub(crate) fn message(&self) -> String {
        let warning = self.persistence_warning();
        format!(
            "background process [{}] {} {}{warning}. Inspect proc_status id={} for captured output (retained log {}). \
             Process exit is not benchmark acceptance or a verified solve.",
            self.id,
            self.name,
            self.state,
            self.id,
            self.log.display()
        )
    }

    pub(crate) fn loop_message(&self) -> String {
        format!(
            "background process [{}] {} {}{}. {} id={} log={}",
            self.id,
            self.name,
            self.state,
            self.persistence_warning(),
            crate::agent::harness::book::ow_ledgers::PROC_NOTES,
            self.id,
            self.log.display()
        )
    }

    fn persistence_warning(&self) -> String {
        self.persistence_error
            .as_ref()
            .map(|error| format!("; terminal receipt could not be persisted: {error}"))
            .unwrap_or_default()
    }
}

fn completion_notices() -> &'static Mutex<BTreeMap<PathBuf, VecDeque<ProcCompletion>>> {
    static NOTICES: OnceLock<Mutex<BTreeMap<PathBuf, VecDeque<ProcCompletion>>>> = OnceLock::new();
    NOTICES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(crate) fn take_completions(workspace: &Path, limit: usize) -> Vec<ProcCompletion> {
    let Ok(mut projects) = completion_notices().try_lock() else {
        return Vec::new();
    };
    let Some(pending) = projects.get_mut(workspace) else {
        return Vec::new();
    };
    let count = limit.min(8).min(pending.len());
    let notices = pending.drain(..count).collect();
    if pending.is_empty() {
        projects.remove(workspace);
    }
    notices
}

fn dismiss_completion(workspace: &Path, id: u64) {
    if let Ok(mut projects) = completion_notices().lock()
        && let Some(pending) = projects.get_mut(workspace)
    {
        pending.retain(|item| item.id != id);
        if pending.is_empty() {
            projects.remove(workspace);
        }
    }
}

fn ensure_completion_reaper() -> Result<(), String> {
    static REAPER: OnceLock<Result<(), String>> = OnceLock::new();
    REAPER
        .get_or_init(|| {
            std::thread::Builder::new()
                .name("angel-proc-reaper".into())
                .spawn(|| {
                    let mut cursor = 0;
                    loop {
                        reap_completion_batch(&mut cursor);
                        std::thread::sleep(Duration::from_millis(250));
                    }
                })
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .clone()
}

const COMPLETION_NOTICES_PER_PROJECT: usize = 128;
const COMPLETION_NOTICES_TOTAL: usize = 1024;

fn enqueue_completion(workspace: &Path, completion: &ProcCompletion) -> bool {
    let Ok(mut notices) = completion_notices().try_lock() else {
        return false;
    };
    enqueue_completion_into(&mut notices, workspace, completion)
}

fn enqueue_completion_into(
    notices: &mut BTreeMap<PathBuf, VecDeque<ProcCompletion>>,
    workspace: &Path,
    completion: &ProcCompletion,
) -> bool {
    if notices
        .get(workspace)
        .is_some_and(|queue| queue.len() >= COMPLETION_NOTICES_PER_PROJECT)
        || notices.values().map(VecDeque::len).sum::<usize>() >= COMPLETION_NOTICES_TOTAL
    {
        return false;
    }
    notices
        .entry(workspace.to_path_buf())
        .or_default()
        .push_back(completion.clone());
    true
}

fn reap_completion_batch(cursor: &mut u64) {
    use std::ops::Bound::{Excluded, Unbounded};
    let mut finished = Vec::new();
    let mut submissions = Vec::new();
    {
        let Ok(mut procs) = table().try_lock() else {
            return;
        };
        let ids: Vec<u64> = procs
            .range((Excluded(*cursor), Unbounded))
            .take(64)
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            *cursor = 0;
            return;
        }
        for id in ids {
            *cursor = id;
            let entry = procs.get_mut(&id).expect("selected live table entry");
            entry.poll();
            if entry.exit.is_some()
                && (entry.log_pumps.iter().all(|pump| pump.is_finished())
                    || entry.submit_context.as_ref().is_some_and(|context| {
                        context
                            .output
                            .lock()
                            .is_ok_and(|output| output.receipt().is_some())
                    }))
                && let Some(context) = entry.submit_context.take()
            {
                submissions.push((
                    entry.command.clone(),
                    context.workspace,
                    entry.exit_code(),
                    entry.log.clone(),
                    context.model,
                    context.turn,
                    context.output,
                    Arc::clone(&entry.log_warning),
                ));
            }
            if let Some(completion) = entry.pending_completion.take() {
                if !entry.exit_observed
                    && !enqueue_completion(&entry.notification_workspace, &completion)
                {
                    entry.pending_completion = Some(completion);
                }
                continue;
            }
            if entry.completion_reported || entry.exit.is_none() {
                continue;
            }
            entry.completion_reported = true;
            let suppress_notice = entry.exit_observed;
            let receipt = entry.receipt.take();
            let terminal_path = receipt
                .as_ref()
                .and_then(|p| p.parent()?.parent())
                .map(|dir| {
                    dir.join("completions")
                        .join(format!("{id}-{}.json", entry.pid))
                });
            let (state, exit_code, outcome) = {
                let exit = entry.exit.as_ref().expect("checked above");
                (exit.to_string(), exit.code(), exit.outcome(entry.cancelled))
            };
            let completion = ProcCompletion {
                id,
                name: entry.name.clone(),
                state,
                exit_code,
                log: entry.log.clone(),
                receipt: terminal_path.clone(),
                persistence_error: None,
            };
            let body = serde_json::json!({
                "schema": "angel-proc-completion/v1", "id": id, "pid": entry.pid,
                "name": entry.name, "command": entry.command, "log": entry.log,
                "project_root": entry.project_root, "project_key": entry.project_key,
                "exit": completion.state, "exit_code": completion.exit_code,
                "ok": outcome.ok,
                "confinement": entry.confinement,
                "completed_unix": now_unix(), "owner_pid": std::process::id(),
                "acceptance": "unverified",
                "kill": entry.kill,
                "status": outcome.status,
                "verification": outcome.verification,
            });
            finished.push((
                entry.notification_workspace.clone(),
                completion,
                receipt,
                body,
                suppress_notice,
            ));
        }
    }
    for (command, workspace, exit, log, model, turn, capture, warning) in submissions {
        let _model = crate::agent::harness::run_identity::LiveModelScope::enter(model);
        let _turn = crate::agent::harness::run_identity::LiveTurnScope::enter(turn);
        let output = capture
            .lock()
            .ok()
            .and_then(|capture| capture.receipt().map(str::to_owned))
            .unwrap_or_else(|| read_log_tail(&log, usize::MAX));
        if let Some(error) = crate::agent::tools::submit_identity::journal_execution(
            "proc_run",
            &command,
            Some(&workspace),
            exit,
            &output,
        ) {
            record_log_warning(&warning, format!("submission journal error: {error}"));
        }
    }
    for (workspace, mut completion, running_receipt, body, suppress_notice) in finished {
        if let Some(path) = &completion.receipt {
            let result = serde_json::to_vec_pretty(&body)
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    crate::platform::workspace_store::write_private_atomic(path, &bytes)
                        .map_err(|e| e.to_string())
                });
            match result {
                Ok(()) => {
                    if let Some(path) = running_receipt {
                        remove_receipt(&path);
                    }
                }
                Err(error) => completion.persistence_error = Some(error),
            }
        }
        if !suppress_notice && !enqueue_completion(&workspace, &completion) {
            if let Ok(mut procs) = table().lock()
                && let Some(entry) = procs.get_mut(&completion.id)
                && !entry.exit_observed
            {
                entry.pending_completion = Some(completion);
            }
        }
    }
}

pub(crate) fn stop_owned(owner: usize) {
    stop_owned_for(owner, "owner_reap");
}

pub(crate) fn background_work_pending() -> bool {
    table().try_lock().map_or(true, |entries| {
        entries.values().any(|entry| entry.exit.is_none())
    })
}

pub(crate) fn owned_work_pending(owner: usize, workspace: &Path) -> bool {
    table().try_lock().map_or(true, |mut entries| {
        entries.values_mut().any(|entry| {
            if entry.owner != owner || entry.notification_workspace != workspace {
                return false;
            }
            entry.poll().is_none()
        })
    })
}

pub(crate) fn transfer_owned(from: usize, to: usize) {
    for entry in table().lock().unwrap().values_mut() {
        if entry.owner == from {
            entry.owner = to;
        }
    }
}

pub(crate) fn stop_owned_for(owner: usize, reason: &str) {
    {
        let mut procs = table().lock().unwrap();
        for entry in procs.values_mut().filter(|entry| entry.owner == owner) {
            entry.poll();
        }
    }
    let entries: Vec<_> = table()
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, entry)| entry.owner == owner && entry.exit.is_none())
        .map(|(id, entry)| (*id, entry.notification_workspace.clone()))
        .collect();
    for (id, workspace) in entries {
        let _ = ProcStopTool::new(workspace).call_for(&serde_json::json!({"id": id}), reason);
    }
    let mut cursor = 0;
    loop {
        reap_completion_batch(&mut cursor);
        if cursor == 0 {
            break;
        }
    }
}

pub(crate) fn take_owned_kills(owner: usize) -> Vec<(u64, sandbox::process_owner::KillReceipt)> {
    let mut procs = table().lock().unwrap();
    let mut kills = Vec::new();
    for (id, entry) in procs.iter_mut().filter(|(_, entry)| entry.owner == owner) {
        if let Some(kill) = &entry.kill {
            kills.push((*id, kill.clone()));
        }
        entry.owner = 0;
    }
    kills
}

pub(crate) fn stop_all_owned() {
    let owners: std::collections::BTreeSet<_> = table()
        .lock()
        .unwrap()
        .values()
        .map(|entry| entry.owner)
        .collect();
    for owner in owners {
        stop_owned(owner);
    }
}

fn table() -> &'static Mutex<BTreeMap<u64, ProcEntry>> {
    static TABLE: OnceLock<Mutex<BTreeMap<u64, ProcEntry>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(crate) fn live_job_count() -> usize {
    table()
        .lock()
        .map(|t| {
            t.values()
                .filter(|e| e.exit.is_none() && !e.cancelled)
                .count()
        })
        .unwrap_or(0)
}

fn next_id(cancel: Option<&std::sync::atomic::AtomicBool>) -> Result<u64, String> {
    let directory = proc_dir();
    std::fs::create_dir_all(&directory).map_err(|e| format!("process ID directory: {e}"))?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(directory.join(".id-allocation.lock"))
        .map_err(|e| format!("process ID lock: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err("process launch cancelled while allocating handle".to_string());
        }
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if !matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
        ) {
            return Err(format!("process ID lock: {error}"));
        }
        if Instant::now() >= deadline {
            return Err("process ID allocator busy; no process was launched".to_string());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let counter = directory.join(".next-id");
    let id = match std::fs::read_to_string(&counter) {
        Ok(value) => value
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or("invalid process ID counter; no process was launched")?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => first_free_id(),
        Err(error) => return Err(format!("read process ID counter: {error}")),
    };
    let next = id.checked_add(1).ok_or("process handle space exhausted")?;
    crate::platform::workspace_store::write_private_atomic(
        &counter,
        format!("{next}\n").as_bytes(),
    )?;
    Ok(id)
}

fn first_free_id() -> u64 {
    load_receipts()
        .iter()
        .map(|r| r.id)
        .max()
        .map_or(1, |m| m.saturating_add(1))
}

fn proc_confinement_label() -> String {
    if crate::platform::yolo::enabled() {
        "yolo-command-authority".into()
    } else if std::env::var("ANGEL_SANDBOX_PROFILE")
        .map(|v| v.eq_ignore_ascii_case("sealed"))
        .unwrap_or(false)
    {
        "blocked-write".into()
    } else {
        "temp-root".into()
    }
}

pub(crate) fn proc_dir() -> PathBuf {
    if let Ok(d) = std::env::var("ANGEL_PROC_DIR")
        && !d.trim().is_empty()
    {
        return PathBuf::from(d);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".angelX").join("proc")
}

pub(crate) fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(24)
        .collect();
    let cleaned = cleaned.trim_matches('-').to_string();
    if cleaned.is_empty() {
        "proc".to_string()
    } else {
        cleaned
    }
}

pub(crate) fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

fn read_log_tail(path: &PathBuf, n: usize) -> String {
    read_log_output(path, n, None)
}

fn current_log_len(path: &PathBuf) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}

fn read_log_delta(path: &PathBuf, offset: u64, n: usize) -> Option<(String, u64)> {
    use std::io::{Seek, SeekFrom};
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let directory = open_log_directory(parent, false).ok()?;
    let name = path.file_name()?;
    let mut f = open_log_file(&directory, name, false).ok()?;
    let len = f.metadata().ok()?.len();
    if len < offset {
        // Log rotated or truncated; let caller fall back to full tail.
        return None;
    }
    if len == offset {
        return Some((String::new(), len));
    }
    const WINDOW: u64 = 64 * 1024;
    let delta = len - offset;
    let start = if delta > WINDOW { len - WINDOW } else { offset };
    let _ = f.seek(SeekFrom::Start(start));
    let mut buf = Vec::new();
    let _ = (&mut f).take(WINDOW).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(n);
    Some((lines[from..].join("\n"), len))
}

fn read_log_output(path: &PathBuf, n: usize, contains: Option<&str>) -> String {
    let window: u64 = if contains.is_some() {
        8 * 1024 * 1024
    } else {
        64 * 1024
    };
    use std::io::{Seek, SeekFrom};
    let rotated = rotated_log_path(path);
    let mut buf = Vec::new();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let Ok(directory) = open_log_directory(parent, false) else {
        return "(log unreadable)".to_string();
    };
    for candidate in [&rotated, path] {
        let Some(name) = candidate.file_name() else {
            continue;
        };
        let Ok(mut f) = open_log_file(&directory, name, false) else {
            continue;
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len > window {
            let _ = f.seek(SeekFrom::End(-(window as i64)));
        }
        let _ = (&mut f).take(window).read_to_end(&mut buf);
        if !buf.is_empty() && buf.last() != Some(&b'\n') {
            buf.push(b'\n');
        }
    }
    if buf.is_empty() {
        return "(log unreadable)".to_string();
    }
    let text = String::from_utf8_lossy(&buf);
    if let Some(needle) = contains {
        let matching: Vec<&str> = text.lines().filter(|line| line.contains(needle)).collect();
        let start = matching.len().saturating_sub(n);
        return format!(
            "[literal filter {needle:?}: {} matches in up to 8 MiB per retained log file; showing last {}]\n{}",
            matching.len(),
            matching.len() - start,
            matching[start..].join("\n")
        );
    }
    tail_lines(&text, n)
}

fn proc_log_max_bytes() -> u64 {
    std::env::var("ANGEL_PROC_LOG_MAX_BYTES")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(8 * 1024 * 1024)
        .clamp(2, 1024 * 1024 * 1024)
}

fn rotated_log_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

fn log_name(name: &OsStr) -> std::io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in process log path")
    })
}

fn open_log_at(directory: &File, name: &OsStr, flags: i32) -> std::io::Result<File> {
    let name = log_name(name)?;
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            0o600,
        )
    };
    if fd < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

fn open_log_directory(path: &Path, create: bool) -> std::io::Result<File> {
    use std::path::Component;
    let mut directory = File::open(if path.is_absolute() { "/" } else { "." })?;
    for component in path.components() {
        let name = match component {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(name) => name,
            Component::ParentDir => OsStr::new(".."),
            Component::Prefix(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "unsupported process log path prefix",
                ));
            }
        };
        let next = match open_log_at(&directory, name, libc::O_RDONLY | libc::O_DIRECTORY) {
            Err(error) if create && error.kind() == std::io::ErrorKind::NotFound => {
                let c_name = log_name(name)?;
                if unsafe { libc::mkdirat(directory.as_raw_fd(), c_name.as_ptr(), 0o700) } < 0 {
                    let error = std::io::Error::last_os_error();
                    if error.kind() != std::io::ErrorKind::AlreadyExists {
                        return Err(error);
                    }
                }
                open_log_at(&directory, name, libc::O_RDONLY | libc::O_DIRECTORY)?
            }
            other => other?,
        };
        directory = next;
    }
    if directory.metadata()?.uid() != unsafe { libc::geteuid() } {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "process log directory has another owner",
        ));
    }
    Ok(directory)
}

fn open_log_file(directory: &File, name: &OsStr, create: bool) -> std::io::Result<File> {
    let flags = if create {
        libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT | libc::O_EXCL
    } else {
        libc::O_RDONLY
    };
    let file = open_log_at(directory, name, flags)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != unsafe { libc::geteuid() } || metadata.nlink() != 1
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "process log is not a singly-linked owner file",
        ));
    }
    if create {
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

fn log_stat_at(directory: &File, name: &OsStr) -> std::io::Result<libc::stat> {
    let name = log_name(name)?;
    let mut info = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            directory.as_raw_fd(),
            name.as_ptr(),
            info.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } < 0
    {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { info.assume_init() })
    }
}

fn private_log_stat(info: &libc::stat) -> bool {
    info.st_mode & libc::S_IFMT == libc::S_IFREG
        && info.st_uid == unsafe { libc::geteuid() }
        && info.st_nlink == 1
        && info.st_mode & 0o777 == 0o600
}

fn check_log_name(directory: &File, name: &OsStr, file: &File) -> std::io::Result<()> {
    let named = log_stat_at(directory, name)?;
    let opened = file.metadata()?;
    #[allow(clippy::unnecessary_cast)]
    let same_identity = (named.st_dev as u64, named.st_ino as u64) == (opened.dev(), opened.ino());
    if !private_log_stat(&named) || !same_identity {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "process log path no longer names its private file",
        ));
    }
    Ok(())
}

struct RotatingLog {
    directory: File,
    name: OsString,
    file: File,
    segment_bytes: u64,
    current_bytes: u64,
}

impl RotatingLog {
    fn new(path: PathBuf, max_bytes: u64) -> Result<Self, String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let name = path
            .file_name()
            .ok_or_else(|| format!("log {path:?}: missing file name"))?
            .to_os_string();
        let directory = open_log_directory(parent, true)
            .map_err(|error| format!("log directory {parent:?}: {error}"))?;
        let file = open_log_file(&directory, &name, true)
            .map_err(|error| format!("log {path:?}: {error}"))?;
        Ok(Self {
            directory,
            name,
            file,
            segment_bytes: max_bytes.div_ceil(2).max(1),
            current_bytes: 0,
        })
    }

    fn append(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        check_log_name(&self.directory, &self.name, &self.file)?;
        let bytes = if bytes.len() as u64 > self.segment_bytes {
            &bytes[bytes.len().saturating_sub(self.segment_bytes as usize)..]
        } else {
            bytes
        };
        if self.current_bytes > 0
            && self.current_bytes.saturating_add(bytes.len() as u64) > self.segment_bytes
        {
            let mut rotated = self.name.clone();
            rotated.push(".1");
            match log_stat_at(&self.directory, &rotated) {
                Ok(info) if !private_log_stat(&info) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "rotated process log is not a private owner file",
                    ));
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let from = log_name(&self.name)?;
            let to = log_name(&rotated)?;
            if unsafe {
                libc::renameat(
                    self.directory.as_raw_fd(),
                    from.as_ptr(),
                    self.directory.as_raw_fd(),
                    to.as_ptr(),
                )
            } < 0
            {
                return Err(std::io::Error::last_os_error());
            }
            check_log_name(&self.directory, &rotated, &self.file)?;
            self.file = open_log_file(&self.directory, &self.name, true)?;
            self.current_bytes = 0;
        }
        self.file.write_all(bytes)?;
        self.current_bytes = self.current_bytes.saturating_add(bytes.len() as u64);
        Ok(())
    }
}

fn spawn_log_pump(
    reader: impl Read + Send + 'static,
    log: Arc<Mutex<RotatingLog>>,
    log_warning: Arc<Mutex<Option<String>>>,
    stream: &'static str,
    submission: Option<Arc<Mutex<crate::agent::tools::submit_identity::DispatchCapture>>>,
) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("angel-proc-log".to_string())
        .spawn(move || pump_log(reader, log, log_warning, stream, submission))
        .ok()
}

fn record_log_warning(log_warning: &Mutex<Option<String>>, warning: String) {
    if let Ok(mut current) = log_warning.lock() {
        current.get_or_insert(warning);
    }
}

fn pump_log(
    mut reader: impl Read,
    log: Arc<Mutex<RotatingLog>>,
    log_warning: Arc<Mutex<Option<String>>>,
    stream: &str,
    submission: Option<Arc<Mutex<crate::agent::tools::submit_identity::DispatchCapture>>>,
) {
    let mut chunk = [0u8; 16 * 1024];
    let mut logging = true;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if let Some(capture) = &submission
                    && let Ok(mut capture) = capture.lock()
                {
                    capture.observe(stream, &chunk[..read]);
                }
                if !logging {
                    continue;
                }
                match log.lock() {
                    Ok(mut log) => {
                        if let Err(error) = log.append(&chunk[..read]) {
                            record_log_warning(
                                &log_warning,
                                format!("{stream} log write failed: {error}"),
                            );
                            logging = false;
                        }
                    }
                    Err(_) => {
                        record_log_warning(
                            &log_warning,
                            format!("{stream} log writer lock was poisoned"),
                        );
                        logging = false;
                    }
                }
            }
            Err(error) => {
                record_log_warning(&log_warning, format!("{stream} pipe read failed: {error}"));
                break;
            }
        }
    }
}

fn fmt_uptime(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}h{:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn receipts_enabled() -> bool {
    env_flag("ANGEL_PROC_RECEIPTS", true)
}

pub(crate) fn receipts_dir() -> PathBuf {
    proc_dir().join("receipts")
}

struct Receipt {
    id: u64,
    pid: u32,
    pgid: libc::pid_t,
    name: String,
    command: String,
    log: PathBuf,
    project_root: PathBuf,
    project_key: String,
    started_unix: u64,
    starttime_ticks: u64,
    exit: Option<String>,
    path: PathBuf,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn proc_stat_fields(pid: u32) -> Option<(char, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = stat.rsplit_once(')')?.1;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let starttime = fields.nth(18)?.parse().ok()?;
    Some((state, starttime))
}

#[cfg(target_os = "macos")]
fn proc_stat_fields(pid: u32) -> Option<(char, u64)> {
    let pid_arg = i32::try_from(pid).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let written = unsafe {
        libc::proc_pidinfo(
            pid_arg,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast::<libc::c_void>(),
            size,
        )
    };
    if written != size {
        return None;
    }
    let info = unsafe { info.assume_init() };
    if info.pbi_pid != pid || info.pbi_start_tvusec >= 1_000_000 {
        return None;
    }
    let birth = info
        .pbi_start_tvsec
        .checked_mul(1_000_000)?
        .checked_add(info.pbi_start_tvusec)?;
    let state = if info.pbi_status == libc::SZOMB {
        'Z'
    } else {
        'S'
    };
    Some((state, birth))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn proc_stat_fields(_pid: u32) -> Option<(char, u64)> {
    None
}

fn receipt_alive(receipt: &Receipt) -> bool {
    if receipt.exit.is_some() || receipt.starttime_ticks == 0 {
        return false;
    }
    match proc_stat_fields(receipt.pid) {
        Some((state, starttime)) => {
            starttime == receipt.starttime_ticks && !matches!(state, 'Z' | 'X' | 'x')
        }
        None => false,
    }
}

fn write_receipt(
    id: u64,
    pid: u32,
    name: &str,
    command: &str,
    log: &Path,
    identity: &crate::platform::workspace_store::RepoIdentity,
) -> Result<PathBuf, String> {
    let starttime_ticks = proc_stat_fields(pid).map(|(_, t)| t).unwrap_or(0);
    let path = receipts_dir().join(format!("{id}-{pid}.json"));
    let body = serde_json::json!({
        "id": id,
        "pid": pid,
        "pgid": pid,
        "name": name,
        "command": command,
        "log": log.display().to_string(),
        "project_root": identity.root.display().to_string(),
        "project_key": identity.key,
        "started_unix": now_unix(),
        "starttime_ticks": starttime_ticks,
        "owner_pid": std::process::id(),
    });
    let bytes = serde_json::to_vec_pretty(&body).map_err(|e| e.to_string())?;
    crate::platform::workspace_store::write_private_atomic(&path, &bytes)
        .map_err(|error| format!("receipt {}: {error}", path.display()))?;
    Ok(path)
}

fn receipt_from_value(v: &Value, path: PathBuf) -> Option<Receipt> {
    let pid = v["pid"].as_u64()? as u32;
    Some(Receipt {
        id: v["id"].as_u64()?,
        pid,
        pgid: v["pgid"].as_i64().unwrap_or(pid as i64) as libc::pid_t,
        name: v["name"].as_str()?.to_string(),
        command: v["command"].as_str().unwrap_or("").to_string(),
        log: PathBuf::from(v["log"].as_str()?),
        project_root: PathBuf::from(v["project_root"].as_str()?),
        project_key: v["project_key"].as_str()?.to_string(),
        started_unix: v["started_unix"].as_u64().unwrap_or(0),
        starttime_ticks: v["starttime_ticks"].as_u64().unwrap_or(0),
        exit: v["exit"].as_str().map(str::to_string),
        path,
    })
}

fn load_receipts() -> Vec<Receipt> {
    let mut receipts = Vec::new();
    let directories = [receipts_dir(), proc_dir().join("completions")];
    for entry in directories
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(receipt) = receipt_from_value(&value, path) {
            receipts.push(receipt);
        }
    }
    receipts
}

fn remove_receipt(path: &Path) {
    if let Err(error) = crate::platform::workspace_store::remove_durable(path) {
        eprintln!(
            "[proc] failed to remove receipt {}: {error}",
            path.display()
        );
    }
}

fn find_receipt(
    id: u64,
    identity: &crate::platform::workspace_store::RepoIdentity,
) -> Result<Option<Receipt>, String> {
    let mut found: Option<Receipt> = None;
    for receipt in load_receipts()
        .into_iter()
        .filter(|r| r.id == id && r.project_root == identity.root && r.project_key == identity.key)
    {
        if let Some(prior) = &found {
            if prior.pid != receipt.pid || prior.starttime_ticks != receipt.starttime_ticks {
                return Err(format!(
                    "process handle {id} is ambiguous across stored receipts; no process selected"
                ));
            }
            if prior.exit.is_some() {
                continue;
            }
        }
        found = Some(receipt);
    }
    Ok(found)
}

fn orphaned_receipts(
    identity: &crate::platform::workspace_store::RepoIdentity,
    live: &BTreeMap<u64, ProcEntry>,
) -> Vec<Receipt> {
    load_receipts()
        .into_iter()
        .filter(|r| r.project_root == identity.root && r.project_key == identity.key)
        .filter(|r| live.get(&r.id).is_none_or(|entry| entry.pid != r.pid))
        .collect()
}

pub(crate) struct ProcRunTool {
    workspace: PathBuf,
}

fn cancel_proc_setup(child: &mut Child) -> String {
    let retired = child
        .with_unreaped_identity(|pid| {
            unsafe { libc::killpg(pid, libc::SIGKILL) };
            if unsafe { libc::kill(pid, libc::SIGKILL) } == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        })
        .and_then(|()| child.wait());
    match retired {
        Ok(_) => "process launch cancelled during helper setup".to_string(),
        Err(error) if error.raw_os_error() == Some(libc::ECHILD) => {
            "process launch cancelled during helper setup".to_string()
        }
        Err(error) => format!("process launch cancelled during helper setup (cleanup: {error})"),
    }
}

impl ProcRunTool {
    pub(crate) fn in_dir(dir: PathBuf) -> Self {
        Self { workspace: dir }
    }
}

fn persistent_services_enabled() -> bool {
    env_flag("ANGEL_PROC_PERSISTENT_SERVICES", false)
}

fn persistent_shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn persistent_launch_script(program: &str, lead: &[&str], command: &str, log: &Path) -> String {
    format!(
        "setsid {} {} {} </dev/null >>{} 2>&1 & echo $!",
        persistent_shell_quote(program),
        lead.iter()
            .map(|arg| persistent_shell_quote(arg))
            .collect::<Vec<_>>()
            .join(" "),
        persistent_shell_quote(command),
        persistent_shell_quote(&log.to_string_lossy())
    )
}

fn run_persistent_service(command: &str, name: &str, cwd: &Path) -> Result<String, String> {
    if !persistent_services_enabled() {
        return Err("persistent services are not enabled for this run \
             (set ANGEL_PROC_PERSISTENT_SERVICES=1); use a tracked proc_run job instead"
            .to_string());
    }
    let dir = proc_dir().join("persistent");
    std::fs::create_dir_all(&dir).map_err(|e| format!("persistent log dir: {e}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let log = dir.join(format!("{name}-{stamp}.log"));
    let (shell_program, shell_lead) = crate::agent::tools::shell::proc_shell();
    let script = persistent_launch_script(shell_program, shell_lead, command, &log);
    #[cfg(target_os = "linux")]
    let before_children = sandbox::process_owner::direct_children();
    #[cfg(target_os = "linux")]
    sandbox::process_owner::mark_persistent_used();
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c")
        .arg(&script)
        .current_dir(cwd)
        .stdin(Stdio::null());
    #[cfg(target_os = "linux")]
    {
        let (marker_key, marker_val) = sandbox::process_owner::persistent_env_marker();
        cmd.env(marker_key, marker_val);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("persistent launch failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "persistent launch failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let pid: u32 = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next_back()
        .and_then(|line| line.trim().parse().ok())
        .unwrap_or(0);
    std::thread::sleep(Duration::from_millis(150));
    #[cfg(target_os = "linux")]
    let daemon_pids: Vec<u32> = {
        let mut adopted = Vec::new();
        for (child_pid, start) in sandbox::process_owner::direct_children() {
            if !before_children.contains(&(child_pid, start)) && child_pid as u32 != pid {
                sandbox::process_owner::spare_persistent(child_pid as u32);
                adopted.push(child_pid as u32);
            }
        }
        adopted
    };
    #[cfg(not(target_os = "linux"))]
    let daemon_pids: Vec<u32> = Vec::new();
    let alive = pid > 0 && unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
    if alive {
        #[cfg(target_os = "linux")]
        sandbox::process_owner::spare_persistent(pid);
        Ok(format!(
            "started persistent [{name}] pid {pid} (own session; survives Angel exit; \
             untracked by proc_status/proc_stop — stop via shell kill {pid}); log: {}",
            log.display()
        ))
    } else if !daemon_pids.is_empty() {
        let pids = daemon_pids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!(
            "started persistent [{name}] (self-daemonized pid(s): {pids}; survives Angel exit; \
             untracked by proc_status/proc_stop); log: {}",
            log.display()
        ))
    } else {
        let tail = std::fs::read_to_string(&log)
            .map(|s| s.chars().take(600).collect::<String>())
            .unwrap_or_default();
        Ok(format!(
            "persistent launcher exited (pid {pid} gone): if the command self-daemonizes, \
             prove the endpoint now; otherwise it failed at startup. log: {} — {tail}",
            log.display()
        ))
    }
}

impl Tool for ProcRunTool {
    fn workspace_write_scope_is_opaque(&self, _args: &Value) -> bool {
        true
    }

    fn name(&self) -> &str {
        "proc_run"
    }
    fn def(&self) -> ToolDef {
        crate::agent::harness::core_catalog::baseline_def("proc_run")
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        self.call_with_cancel(args, None)
    }

    fn call_with_cancel(
        &self,
        args: &Value,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<String, String> {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err("process launch cancelled before spawn".into());
        }
        let command = args["command"]
            .as_str()
            .or_else(|| args["script"].as_str())
            .ok_or("missing 'command'")?;
        if command.trim().is_empty() {
            return Err("'command' must not be empty".to_string());
        }
        let stamped_cwd = args["cwd"].as_str().map(PathBuf::from);
        let stamped = crate::agent::tools::submit_identity::stamp(
            command,
            Some(stamped_cwd.as_deref().unwrap_or(&self.workspace)),
        )?;
        let command = stamped.as_ref().map_or(command, |s| s.command.as_str());
        let name = sanitize_name(
            args["name"]
                .as_str()
                .unwrap_or_else(|| command.split_whitespace().next().unwrap_or("proc")),
        );
        if args["persistent"].as_bool() == Some(true) {
            let cwd = args["cwd"]
                .as_str()
                .map(PathBuf::from)
                .unwrap_or_else(|| self.workspace.clone());
            return run_persistent_service(command, &name, &cwd);
        }
        let identity = crate::platform::workspace_store::repo_identity(&self.workspace);
        let dir = proc_dir().join(&identity.key);
        let id = next_id(cancel)?;
        let log = dir.join(format!("{id}-{name}.log"));
        let log_pump = Arc::new(Mutex::new(RotatingLog::new(
            log.clone(),
            proc_log_max_bytes(),
        )?));
        let log_warning = Arc::new(Mutex::new(None));
        let submission_output = stamped.as_ref().map(|_| {
            Arc::new(Mutex::new(
                crate::agent::tools::submit_identity::DispatchCapture::default(),
            ))
        });

        let mut policy = SandboxPolicy::permissive();
        policy.writable_roots.push(self.workspace.clone());
        let (shell_program, shell_lead) = crate::agent::tools::shell::proc_shell();
        let mut shell_argv: Vec<&str> = shell_lead.to_vec();
        shell_argv.push(command);
        let mut cmd = sandbox::command(shell_program, shell_argv, &policy)?;

        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let cwd = args["cwd"]
            .as_str()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.workspace.clone());
        cmd.current_dir(&cwd);
        cmd.process_group(0);
        let sandbox_status = sandbox::status::attach(&mut cmd)
            .map_err(|error| format!("sandbox status channel: {error}"))?;
        let mut child = cmd
            .spawn_owned()
            .map_err(|e| format!("spawn failed: {e}"))?;
        let stdout: ChildStdout = child.stdout.take().ok_or("stdout pipe unavailable")?;
        let stderr: ChildStderr = child.stderr.take().ok_or("stderr pipe unavailable")?;
        let stdout_pump = spawn_log_pump(
            stdout,
            Arc::clone(&log_pump),
            Arc::clone(&log_warning),
            "stdout",
            submission_output.clone(),
        );
        let stderr_pump = spawn_log_pump(
            stderr,
            log_pump,
            Arc::clone(&log_warning),
            "stderr",
            submission_output.clone(),
        );
        #[cfg(target_os = "linux")]
        let sandbox_receipt = loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                crate::agent::harness::exec::set_sandbox_receipt(sandbox_status.receive());
                return Err(cancel_proc_setup(&mut child));
            }
            if let Some(receipt) = sandbox_status.receive() {
                break Some(receipt);
            }
            if child
                .try_wait()
                .map_err(|error| format!("helper wait: {error}"))?
                .is_some()
            {
                break sandbox_status.receive();
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        #[cfg(not(target_os = "linux"))]
        let sandbox_receipt = sandbox_status.receive();
        crate::agent::harness::exec::set_sandbox_receipt(sandbox_receipt.clone());
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err(cancel_proc_setup(&mut child));
        }
        if let Some(error) = sandbox_receipt
            .as_ref()
            .and_then(|receipt| receipt["helper_error"].as_str())
        {
            return Err(format!("outer sandbox helper failed: {error}"));
        }
        let pid = child.id();
        let (receipt, mut receipt_note) = if receipts_enabled() {
            match write_receipt(id, pid, &name, command, &log, &identity) {
                Ok(path) => (Some(path), String::new()),
                Err(e) => (
                    None,
                    format!(
                        "\nreceipt not persisted ({e}) — a cockpit restart will lose track of \
                         this daemon"
                    ),
                ),
            }
        } else {
            (
                None,
                "\n(receipts off: ANGEL_PROC_RECEIPTS=0 — a cockpit restart will lose track of \
                 this daemon)"
                    .to_string(),
            )
        };
        if let (Some(path), Some(sandbox)) = (&receipt, &sandbox_receipt) {
            if let Err(error) = annotate_receipt_sandbox(path, sandbox) {
                receipt_note.push_str(&sandbox_annotation_warning(&error));
            }
        }
        table().lock().unwrap().insert(
            id,
            ProcEntry {
                owner: cancel.map_or(0, |c| c as *const _ as usize),
                cancelled: false,
                kill: None,
                project_root: identity.root,
                project_key: identity.key,
                name: name.clone(),
                command: command.to_string(),
                pid,
                log: log.clone(),
                started: Instant::now(),
                child: JobChild::Spawned(child),
                exit: None,
                completion_reported: false,
                submit_context: submission_output.map(|output| SubmissionContext {
                    workspace: std::fs::canonicalize(&cwd).unwrap_or(cwd),
                    model: crate::agent::harness::run_identity::live_model(),
                    turn: crate::agent::harness::run_identity::live_turn(),
                    output,
                }),
                log_pumps: [stdout_pump, stderr_pump].into_iter().flatten().collect(),
                pending_completion: None,
                notification_workspace: std::fs::canonicalize(&self.workspace)
                    .unwrap_or_else(|_| self.workspace.clone()),
                log_warning,
                receipt,
                confinement: proc_confinement_label(),
                last_read_offset: None,
                exit_observed: false,
            },
        );
        let monitor_note = ensure_completion_reaper()
            .err()
            .map(|error| {
                format!(
                    "\ncompletion monitor unavailable: {error}\n{}",
                    crate::agent::harness::book::d46_recovery::run(&[
                        crate::agent::harness::book::d46_recovery::RETAINED_HANDLE,
                        crate::agent::harness::book::d46_recovery::NO_COMPLETION_NOTICE
                    ])
                )
            })
            .unwrap_or_default();
        Ok(format!(
            "started [{id}] {name} (pid {pid})\n{}",
            crate::agent::harness::book::p_processes::PROC_STARTED.cells()
        ) + &receipt_note
            + &stamped.map_or(String::new(), |s| format!("\n{}", s.notice))
            + &monitor_note)
    }
}

pub(crate) struct HandOff {
    pub(crate) id: u64,
    pub(crate) log: PathBuf,
    pub(crate) sink: Arc<dyn Fn(&[u8]) + Send + Sync>,
}

pub(crate) fn hand_off(
    workspace: &Path,
    command: &str,
    pid: u32,
    exit: std::sync::mpsc::Receiver<std::io::Result<std::process::ExitStatus>>,
    owner: usize,
    already: &[u8],
) -> Result<
    HandOff,
    (
        String,
        std::sync::mpsc::Receiver<std::io::Result<std::process::ExitStatus>>,
    ),
> {
    let identity = crate::platform::workspace_store::repo_identity(workspace);
    let name = sanitize_name(command.split_whitespace().next().unwrap_or("shell"));
    let id = match next_id(None) {
        Ok(id) => id,
        Err(error) => return Err((error, exit)),
    };
    let log = proc_dir()
        .join(&identity.key)
        .join(format!("{id}-{name}.log"));
    let mut writer = match RotatingLog::new(log.clone(), proc_log_max_bytes()) {
        Ok(writer) => writer,
        Err(error) => return Err((error, exit)),
    };
    let log_warning = Arc::new(Mutex::new(None));
    if let Err(error) = writer.append(already) {
        record_log_warning(&log_warning, format!("log write failed: {error}"));
    }
    let writer = Arc::new(Mutex::new(writer));
    let receipt = receipts_enabled()
        .then(|| write_receipt(id, pid, &name, command, &log, &identity).ok())
        .flatten();
    table().lock().unwrap().insert(
        id,
        ProcEntry {
            owner,
            cancelled: false,
            kill: None,
            project_root: identity.root,
            project_key: identity.key,
            name,
            command: command.to_string(),
            pid,
            log: log.clone(),
            started: Instant::now(),
            child: JobChild::HandedOff { exit, status: None },
            exit: None,
            completion_reported: false,
            submit_context: None,
            log_pumps: Vec::new(),
            pending_completion: None,
            notification_workspace: std::fs::canonicalize(workspace)
                .unwrap_or_else(|_| workspace.to_path_buf()),
            log_warning: Arc::clone(&log_warning),
            receipt,
            confinement: proc_confinement_label(),
            last_read_offset: None,
            exit_observed: false,
        },
    );
    let _ = ensure_completion_reaper();
    let sink: Arc<dyn Fn(&[u8]) + Send + Sync> =
        Arc::new(move |bytes: &[u8]| match writer.lock() {
            Ok(mut writer) => {
                if let Err(error) = writer.append(bytes) {
                    record_log_warning(&log_warning, format!("log write failed: {error}"));
                }
            }
            Err(_) => record_log_warning(&log_warning, "log writer lock was poisoned".into()),
        });
    Ok(HandOff { id, log, sink })
}

pub(crate) struct ProcStatusTool {
    workspace: PathBuf,
}

impl ProcStatusTool {
    fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}

impl Tool for ProcStatusTool {
    fn name(&self) -> &str {
        "proc_status"
    }
    fn def(&self) -> ToolDef {
        crate::agent::harness::core_catalog::baseline_def("proc_status")
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        self.status(args, false)
    }
}

impl ProcStatusTool {
    fn status(&self, args: &Value, since_last_look: bool) -> Result<String, String> {
        let identity = crate::platform::workspace_store::repo_identity(&self.workspace);
        let contains = match args.get("contains") {
            None => None,
            Some(value) => {
                let needle = value.as_str().ok_or("contains must be a string")?;
                if needle.is_empty() || needle.len() > 256 || needle.contains(['\n', '\r']) {
                    return Err("contains requires 1–256 UTF-8 bytes without newlines".into());
                }
                if args["id"].as_u64().is_none() {
                    return Err("contains requires a process id from proc_run".into());
                }
                Some(needle)
            }
        };
        if let Some(id) = args["id"].as_u64() {
            let requested_wait_ms = args["wait_ms"].as_u64().unwrap_or(0);
            let honored_wait = crate::platform::yolo::enabled() && requested_wait_ms > 0;
            if honored_wait {
                let wait_deadline = Duration::from_millis(requested_wait_ms.min(60_000));
                let started = Instant::now();
                loop {
                    let still_running = {
                        let mut procs = table().lock().unwrap();
                        procs
                            .get_mut(&id)
                            .filter(|entry| {
                                entry.project_root == identity.root
                                    && entry.project_key == identity.key
                            })
                            .is_some_and(|entry| entry.poll().is_none())
                    };
                    if !still_running || started.elapsed() >= wait_deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            let explicit_tail = args.get("tail_lines").is_some();
            let n = args["tail_lines"].as_u64().unwrap_or(40).clamp(1, 400) as usize;
            let found = {
                let mut procs = table().lock().unwrap();
                procs
                    .get_mut(&id)
                    .filter(|entry| {
                        entry.project_root == identity.root && entry.project_key == identity.key
                    })
                    .map(|entry| {
                        let state = entry.state();
                        let exited_ws = if entry.exit.is_some() {
                            entry.exit_observed = true;
                            entry.pending_completion = None;
                            Some(entry.notification_workspace.clone())
                        } else {
                            None
                        };
                        (
                            entry.name.clone(),
                            state,
                            entry.started.elapsed(),
                            entry.pid,
                            entry.command.clone(),
                            entry.log.clone(),
                            entry
                                .log_warning
                                .lock()
                                .ok()
                                .and_then(|warning| warning.clone()),
                            entry.exit.is_none(),
                            entry.exit.as_ref().is_none_or(JobExit::is_clean),
                            entry.last_read_offset,
                            exited_ws,
                        )
                    })
            };
            let Some(snapshot) = found else {
                return adopted_status(id, &identity, n, requested_wait_ms, contains);
            };
            if let Some(ws) = snapshot.10.as_deref() {
                dismiss_completion(ws, id);
            }
            let incremental = contains.is_none()
                && !explicit_tail
                && ((since_last_look && snapshot.7)
                    || env_flag("ANGEL_PROC_STATUS_INCREMENTAL", false));
            let mut is_delta_poll = false;
            let prev_offset = if since_last_look && snapshot.7 {
                Some(snapshot.9.unwrap_or(0))
            } else {
                snapshot.9
            };
            let mut tail = if incremental && let Some(prev_off) = prev_offset {
                match read_log_delta(&snapshot.5, prev_off, n) {
                    Some((delta, new_len)) => {
                        is_delta_poll = true;
                        if let Ok(mut procs) = table().lock()
                            && let Some(entry) = procs.get_mut(&id)
                        {
                            entry.last_read_offset = Some(new_len);
                        }
                        delta
                    }
                    None => {
                        if let Some(new_len) = current_log_len(&snapshot.5)
                            && let Ok(mut procs) = table().lock()
                            && let Some(entry) = procs.get_mut(&id)
                        {
                            entry.last_read_offset = Some(new_len);
                        }
                        read_log_tail(&snapshot.5, n)
                    }
                }
            } else {
                if incremental
                    && let Some(new_len) = current_log_len(&snapshot.5)
                    && let Ok(mut procs) = table().lock()
                    && let Some(entry) = procs.get_mut(&id)
                {
                    entry.last_read_offset = Some(new_len);
                }
                match contains {
                    Some(_) => read_log_output(&snapshot.5, n, contains),
                    None => read_log_tail(&snapshot.5, n),
                }
            };
            const MAX: usize = 16_000;
            if tail.len() > MAX {
                truncate_to_char_boundary(&mut tail, MAX);
                tail.push_str("…[truncated]");
            }
            let log_warning = snapshot
                .6
                .as_deref()
                .map(|warning| {
                    format!("\nlog warning: {warning}; later output was drained but not retained")
                })
                .unwrap_or_default();
            let (running, reads_ok) = (snapshot.7, snapshot.8);
            let running_note = if running {
                snapshot_running_trailer(if honored_wait { 0 } else { requested_wait_ms })
            } else {
                String::new()
            };
            let text = if is_delta_poll {
                let delta_trailer = if since_last_look {
                    running_note.as_str()
                } else {
                    ""
                };
                if tail.trim().is_empty() {
                    format!(
                        "[{id}] {} — {}, up {} (pid {}) · no new output since last check",
                        snapshot.0,
                        snapshot.1,
                        fmt_uptime(snapshot.2),
                        snapshot.3,
                    ) + &log_warning
                        + delta_trailer
                } else {
                    format!(
                        "[{id}] {} — {}, up {} (pid {})\n--- new log output ---\n{tail}",
                        snapshot.0,
                        snapshot.1,
                        fmt_uptime(snapshot.2),
                        snapshot.3,
                    ) + &log_warning
                        + delta_trailer
                }
            } else {
                let captured = crate::agent::harness::book::d46_recovery::CAPTURED_OUTPUT.cells();
                format!(
                    "[{id}] {} — {}, up {} (pid {})\ncmd: {}\n{captured} id={id}\n--- captured log ---\n{tail}",
                    snapshot.0,
                    snapshot.1,
                    fmt_uptime(snapshot.2),
                    snapshot.3,
                    snapshot.4,
                ) + &log_warning
                    + &running_note
            };
            return if reads_ok { Ok(text) } else { Err(text) };
        }
        let mut procs = table().lock().unwrap();
        let mut lines = Vec::new();
        let mut failed = false;
        for (id, entry) in procs.iter_mut().filter(|(_, entry)| {
            entry.project_root == identity.root && entry.project_key == identity.key
        }) {
            let state = entry.state();
            failed |= !entry.exit.as_ref().is_none_or(JobExit::is_clean);
            let log_state = if entry
                .log_warning
                .lock()
                .ok()
                .is_some_and(|warning| warning.is_some())
            {
                ", log degraded"
            } else {
                ""
            };
            lines.push(format!(
                "[{id}] {} — {state}, up {} (pid {}){log_state} — {}",
                entry.name,
                fmt_uptime(entry.started.elapsed()),
                entry.pid,
                entry.command
            ));
        }
        if receipts_enabled() {
            for receipt in orphaned_receipts(&identity, &procs) {
                if let Some(exit) = &receipt.exit {
                    failed |= !is_clean_label(exit);
                    lines.push(format!(
                        "[{}] {} — {exit} (retained terminal receipt) {} id={}",
                        receipt.id,
                        receipt.name,
                        crate::agent::harness::book::d46_recovery::INSPECT_RECEIPT.cells(),
                        receipt.id
                    ));
                } else if receipt_alive(&receipt) {
                    let up = now_unix().saturating_sub(receipt.started_unix);
                    lines.push(format!(
                        "[{}] {} — adopted from previous session · running, up {} (pid {}) — {}",
                        receipt.id,
                        receipt.name,
                        fmt_uptime(Duration::from_secs(up)),
                        receipt.pid,
                        receipt.command
                    ));
                } else {
                    let tail = read_log_tail(&receipt.log, 5).replace('\n', "\n    ");
                    lines.push(format!(
                        "[{}] {} — vanished — exit unknown (pid {}, daemon from a previous \
                         session) — {}\n    last log lines: {tail}",
                        receipt.id, receipt.name, receipt.pid, receipt.command
                    ));
                    failed = true;
                }
            }
        }
        let mut out = if lines.is_empty() {
            "no background processes in this project".to_string()
        } else {
            lines.join("\n")
        };
        if !receipts_enabled() {
            out.push_str(
                "\n(receipts off: ANGEL_PROC_RECEIPTS=0 — daemons from previous sessions are \
                 not tracked)",
            );
        }
        if failed { Err(out) } else { Ok(out) }
    }
}

fn snapshot_running_trailer(requested_wait_ms: u64) -> String {
    let route = crate::agent::harness::book::p_processes::PROC_RUNNING.cells();
    if requested_wait_ms == 0 {
        format!("\nstill running\n{route}")
    } else {
        format!("\nstill running — snapshot only; wait_ms was ignored\n{route}")
    }
}

fn adopted_status(
    id: u64,
    identity: &crate::platform::workspace_store::RepoIdentity,
    n: usize,
    requested_wait_ms: u64,
    contains: Option<&str>,
) -> Result<String, String> {
    if !receipts_enabled() {
        return Err(format!(
            "unknown proc id {id} in this project (receipts off: ANGEL_PROC_RECEIPTS=0, so \
             daemons from previous sessions are not tracked)"
        ));
    }
    let receipt = find_receipt(id, identity)?
        .ok_or_else(|| format!("unknown proc id {id} in this project"))?;
    let alive = receipt_alive(&receipt);
    let mut tail = match contains {
        Some(_) => read_log_output(&receipt.log, n, contains),
        None => read_log_tail(&receipt.log, n),
    };
    const MAX: usize = 16_000;
    if tail.len() > MAX {
        truncate_to_char_boundary(&mut tail, MAX);
        tail.push_str("…[truncated]");
    }
    let captured = crate::agent::harness::book::d46_recovery::CAPTURED_OUTPUT.cells();
    if let Some(exit) = &receipt.exit {
        let text = format!(
            "[{id}] {} — {exit} (retained terminal receipt)\ncmd: {}\n{captured} id={id}\n--- captured log ---\n{tail}",
            receipt.name, receipt.command,
        );
        if is_clean_label(exit) {
            Ok(text)
        } else {
            Err(text)
        }
    } else if alive {
        let up = now_unix().saturating_sub(receipt.started_unix);
        Ok(format!(
            "[{id}] {} — adopted from previous session · running, up {} (pid {})\ncmd: {}\n{captured} id={id}\n--- captured log ---\n{tail}{}",
            receipt.name,
            fmt_uptime(Duration::from_secs(up)),
            receipt.pid,
            receipt.command,
            snapshot_running_trailer(requested_wait_ms),
        ))
    } else {
        Err(format!(
            "[{id}] {} — vanished — exit unknown (pid {}, daemon from a previous session); \
             receipt retained; verification inconclusive\ncmd: {}\n{captured} id={id}\n--- captured log ---\n{tail}",
            receipt.name, receipt.pid, receipt.command,
        ))
    }
}

pub(crate) struct ProcStopTool {
    workspace: PathBuf,
}

impl ProcStopTool {
    pub(crate) fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}

impl Tool for ProcStopTool {
    fn name(&self) -> &str {
        "proc_stop"
    }
    fn def(&self) -> ToolDef {
        crate::agent::harness::core_catalog::baseline_def("proc_stop")
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        self.call_for(args, "proc_stop")
    }
}

impl ProcStopTool {
    fn call_for(&self, args: &Value, reason: &str) -> Result<String, String> {
        let id = args["id"].as_u64().ok_or("missing 'id'")?;
        let mut procs = table().lock().unwrap();
        let identity = crate::platform::workspace_store::repo_identity(&self.workspace);
        let Some(entry) = procs.get_mut(&id).filter(|entry| {
            entry.project_root == identity.root && entry.project_key == identity.key
        }) else {
            drop(procs);
            return adopted_stop(id, &identity);
        };
        if let Some(exit) = &entry.exit {
            return Ok(format!("[{id}] {} already {exit}", entry.name));
        }
        entry.poll();
        if let Some(exit) = &entry.exit {
            return Ok(format!("[{id}] {} already {exit}", entry.name));
        }
        entry.cancelled = true;
        entry.kill.get_or_insert_with(|| {
            sandbox::process_owner::KillReceipt::new(
                None,
                reason,
                if reason == "proc_stop" {
                    "proc_stop"
                } else {
                    "turn_owner"
                },
            )
        });
        let pgid = entry.pid as libc::pid_t;
        unsafe {
            libc::killpg(pgid, libc::SIGTERM);
        }
        let grace = Instant::now() + Duration::from_secs(3);
        let (escalated, status) = loop {
            match entry.child.try_wait() {
                Ok(Some(status)) => break (false, Some(status)),
                Ok(None) if Instant::now() >= grace => {
                    unsafe {
                        libc::killpg(pgid, libc::SIGKILL);
                    }
                    break (true, entry.child.wait().ok());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(format!("wait failed: {e}")),
            }
        };
        unsafe {
            libc::killpg(pgid, libc::SIGKILL);
        }
        use std::os::unix::process::ExitStatusExt;
        if let Some(kill) = entry.kill.as_mut() {
            kill.signal = status.and_then(|status| status.signal());
        }
        let exit = JobExit::stopped(status, escalated);
        let text = format!(
            "[{id}] {} {exit} — log kept at {}",
            entry.name,
            entry.log.display()
        );
        entry.exit = Some(exit);
        Ok(text)
    }
}

fn adopted_stop(
    id: u64,
    identity: &crate::platform::workspace_store::RepoIdentity,
) -> Result<String, String> {
    if !receipts_enabled() {
        return Err(format!(
            "unknown proc id {id} in this project (receipts off: ANGEL_PROC_RECEIPTS=0, so \
             daemons from previous sessions are not tracked)"
        ));
    }
    let receipt = find_receipt(id, identity)?
        .ok_or_else(|| format!("unknown proc id {id} in this project"))?;
    if let Some(exit) = &receipt.exit {
        return Ok(format!(
            "[{id}] {} already {exit}; terminal receipt retained",
            receipt.name
        ));
    }
    if !receipt_alive(&receipt) {
        remove_receipt(&receipt.path);
        return Ok(format!(
            "[{id}] {} already vanished — exit unknown; receipt cleared, log kept at {}",
            receipt.name,
            receipt.log.display()
        ));
    }
    unsafe {
        libc::killpg(receipt.pgid, libc::SIGTERM);
    }
    let grace = Instant::now() + Duration::from_secs(3);
    let escalated = loop {
        if !receipt_alive(&receipt) {
            break false;
        }
        if Instant::now() >= grace {
            unsafe {
                libc::killpg(receipt.pgid, libc::SIGKILL);
            }
            break true;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if escalated {
        let deadline = Instant::now() + Duration::from_secs(2);
        while receipt_alive(&receipt) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    remove_receipt(&receipt.path);
    Ok(format!(
        "[{id}] {} (adopted from previous session) {} — log kept at {}",
        receipt.name,
        if escalated {
            "killed (SIGKILL after grace)"
        } else {
            "stopped (SIGTERM)"
        },
        receipt.log.display()
    ))
}

const WAIT_MIN_BEFORE_OUTPUT_RETURN: Duration = Duration::from_secs(45);

struct ProcWaitTool {
    workspace: PathBuf,
}

impl Tool for ProcWaitTool {
    fn name(&self) -> &str {
        "proc_wait"
    }

    fn def(&self) -> ToolDef {
        crate::agent::harness::core_catalog::baseline_def("proc_wait")
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        self.call_with_cancel(args, None)
    }

    fn call_with_cancel(
        &self,
        args: &Value,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<String, String> {
        self.wait(args, cancel, WAIT_MIN_BEFORE_OUTPUT_RETURN)
    }
}

impl ProcWaitTool {
    fn wait(
        &self,
        args: &Value,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        min_before_output_return: Duration,
    ) -> Result<String, String> {
        let id = args["id"].as_u64().ok_or("missing or invalid 'id'")?;
        let default_secs: u64 = std::env::var("ANGEL_PROC_WAIT_DEFAULT_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&s| s > 0)
            .unwrap_or_else(|| {
                if crate::platform::yolo::enabled() {
                    180
                } else {
                    30
                }
            });
        let max_secs: u64 = std::env::var("ANGEL_PROC_WAIT_MAX_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&s| s > 0)
            .unwrap_or(600);
        let max_ms = max_secs.saturating_mul(1_000).max(1_000);
        let requested_ms = args["wait_ms"]
            .as_u64()
            .or_else(|| args["timeout_secs"].as_u64().map(|s| s.saturating_mul(1000)))
            .or_else(|| args["wait_secs"].as_u64().map(|s| s.saturating_mul(1000)));
        let max_wait = match requested_ms {
            Some(ms) => Duration::from_millis(ms.clamp(1_000, max_ms)),
            None => Duration::from_secs(default_secs.min(max_secs)),
        };
        let identity = crate::platform::workspace_store::repo_identity(&self.workspace);
        let started = Instant::now();
        let mut adopted = None;
        let mut seen_len: Option<u64> = None;
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err("process wait cancelled; no completion inferred".to_string());
            }
            let mut unseen_output = false;
            let running = {
                let mut entries = table().lock().map_err(|_| "process table unavailable")?;
                entries
                    .get_mut(&id)
                    .filter(|entry| {
                        entry.project_root == identity.root && entry.project_key == identity.key
                    })
                    .map(|entry| {
                        let seen = *seen_len.get_or_insert(entry.last_read_offset.unwrap_or(0));
                        unseen_output = current_log_len(&entry.log).is_some_and(|len| len > seen);
                        entry.poll().is_none()
                    })
            };
            let running = match running {
                Some(running) => running,
                None => {
                    if adopted.is_none() && receipts_enabled() {
                        adopted = find_receipt(id, &identity)?;
                    }
                    adopted.as_ref().is_some_and(receipt_alive)
                }
            };
            if !running || started.elapsed() >= max_wait {
                break;
            }
            if unseen_output && started.elapsed() >= min_before_output_return {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut status_args = args.clone();
        if let Some(obj) = status_args.as_object_mut() {
            obj.remove("wait_ms");
        }
        ProcStatusTool::new(self.workspace.clone()).status(&status_args, true)
    }
}

pub(crate) fn observed_job_command_exit(workspace: &Path, id: u64) -> Option<(String, bool)> {
    let identity = crate::platform::workspace_store::repo_identity(workspace);
    if let Ok(mut entries) = table().lock()
        && let Some(entry) = entries.get_mut(&id)
        && entry.project_root == identity.root
        && entry.project_key == identity.key
    {
        let exit = entry.poll().cloned()?;
        return Some((entry.command.clone(), exit.is_clean()));
    }
    if receipts_enabled()
        && let Ok(Some(receipt)) = find_receipt(id, &identity)
        && let Some(label) = receipt.exit.as_deref()
    {
        return Some((receipt.command, is_clean_label(label)));
    }
    None
}

pub(crate) fn maybe_register_proc_tools(r: &mut ToolRegistry, workspace: Option<PathBuf>) {
    if env_flag("ANGEL_PROC_TOOLS", true) {
        let workspace = workspace
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        r.register(Box::new(ProcRunTool::in_dir(workspace.clone())));
        r.register(Box::new(ProcStatusTool::new(workspace.clone())));
        r.register(Box::new(ProcWaitTool {
            workspace: workspace.clone(),
        }));
        r.register(Box::new(ProcStopTool::new(workspace)));
    }
}

fn annotate_receipt_sandbox(path: &Path, sandbox: &Value) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {error}"))?;
    let mut value: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("parse {error}"))?;
    let Some(object) = value.as_object_mut() else {
        return Err("receipt is not a JSON object".into());
    };
    object.insert(
        "sandbox_profile".into(),
        sandbox.get("sandbox_profile").cloned().unwrap_or(Value::Null),
    );
    object.insert("sandbox".into(), sandbox.clone());
    let encoded = serde_json::to_vec(&value).map_err(|error| format!("encode {error}"))?;
    crate::platform::workspace_store::write_private_atomic(path, &encoded)
        .map_err(|error| format!("write {error}"))
}

fn sandbox_annotation_warning(error: &str) -> String {
    format!(
        "\nreceipt sandbox annotation not persisted ({error}) — restart may not know this daemon's sandbox"
    )
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/proc__tests.rs"]
mod tests;
