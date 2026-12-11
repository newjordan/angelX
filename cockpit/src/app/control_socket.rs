//! Local per-instance 0600 Unix domain control socket for live state
//! inspection and human-first external turn submission (issue #32).
//!
//! Protocol: newline-delimited JSON objects over a same-UID `0o600` Unix
//! socket inside a `0o700` directory, announced via `SessionStart`.
//!
//! Supported requests:
//! - `{"op": "state"}`
//! - `{"op": "submit_turn", "source": "<label>", "idempotency_key": "<opt>", "text": "<data>"}`
//! - `{"op": "subscribe"}`

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

use serde_json::{Value, json};

use crate::agent::club::ChatRole;
use crate::app::{App, ChatMsg, Message, Role};

const MAX_UNIX_SOCKET_BYTES: usize = 100;
const MAX_REQUEST_BYTES: usize = 128 * 1024;
const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_SOURCE_BYTES: usize = 128;
const MAX_IDEMPOTENCY_KEYS: usize = 256;
const MAX_CONCURRENT_CLIENTS: usize = 16;
const SUBMIT_REPLY_TIMEOUT: Duration = Duration::from_secs(2);
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ControlSnapshot {
    pub(crate) session_id: String,
    pub(crate) cwd: String,
    pub(crate) state: &'static str,
    pub(crate) human_draft_active: bool,
    pub(crate) turn_count: usize,
}

impl ControlSnapshot {
    fn to_state_json(&self) -> Value {
        json!({
            "ok": true,
            "session_id": self.session_id,
            "cwd": self.cwd,
            "state": self.state,
            "human_draft_active": self.human_draft_active,
            "turn_count": self.turn_count,
        })
    }
}

pub(crate) struct SubmitTurnRequest {
    pub(crate) source: String,
    pub(crate) idempotency_key: Option<String>,
    pub(crate) text: String,
    pub(crate) reply: mpsc::SyncSender<Value>,
}

struct SharedState {
    snapshot: Mutex<ControlSnapshot>,
    subscribers: Mutex<Vec<mpsc::SyncSender<String>>>,
    active_clients: AtomicUsize,
    shutdown: AtomicBool,
}

impl SharedState {
    fn broadcast(&self, line: &str) {
        let Ok(mut subs) = self.subscribers.lock() else {
            return;
        };
        subs.retain(|tx| match tx.try_send(line.to_string()) {
            Ok(()) => true,
            Err(mpsc::TrySendError::Full(_)) => true,
            Err(mpsc::TrySendError::Disconnected(_)) => false,
        });
    }
}

pub(crate) struct ControlSocketServer {
    path: PathBuf,
    shared: Arc<SharedState>,
    submit_rx: mpsc::Receiver<SubmitTurnRequest>,
    last_snapshot: Option<ControlSnapshot>,
    idempotency: HashMap<String, String>,
    idempotency_order: VecDeque<String>,
    next_turn_seq: u64,
    listener_thread: Option<JoinHandle<()>>,
}

impl ControlSocketServer {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Resolve the default per-instance socket path, respecting
    /// `ANGEL_CONTROL_SOCKET` (set to `"0"` or `"off"` to disable).
    pub(crate) fn default_path() -> io::Result<Option<PathBuf>> {
        if let Some(raw) = std::env::var_os("ANGEL_CONTROL_SOCKET") {
            let s = raw.to_string_lossy();
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == "0" || trimmed.eq_ignore_ascii_case("off") {
                return Ok(None);
            }
            return Ok(Some(PathBuf::from(trimmed)));
        }
        let pid = std::process::id();
        if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR")
            && !xdg.is_empty()
        {
            let candidate = PathBuf::from(xdg)
                .join("angelX")
                .join("control")
                .join(format!("{pid}.sock"));
            if candidate.as_os_str().as_encoded_bytes().len() < MAX_UNIX_SOCKET_BYTES {
                return Ok(Some(candidate));
            }
        }
        let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("no HOME"))?;
        let preferred = PathBuf::from(&home)
            .join(".angelX")
            .join("control")
            .join(format!("{pid}.sock"));
        if preferred.as_os_str().as_encoded_bytes().len() < MAX_UNIX_SOCKET_BYTES {
            return Ok(Some(preferred));
        }
        let tag = &crate::knowledge::cut::sha256_hex(home.as_encoded_bytes())[..12];
        Ok(Some(
            std::env::temp_dir()
                .join(format!("angelx-ctl-{tag}"))
                .join(format!("{pid}.sock")),
        ))
    }

    #[cfg(unix)]
    pub(crate) fn bind_at(path: PathBuf, initial: ControlSnapshot) -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;

        let dir = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "socket path has no parent")
        })?;
        std::fs::create_dir_all(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        cleanup_stale_sockets(dir);
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }

        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;

        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(initial.clone()),
            subscribers: Mutex::new(Vec::new()),
            active_clients: AtomicUsize::new(0),
            shutdown: AtomicBool::new(false),
        });
        let (submit_tx, submit_rx) = mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let listener_thread = thread::Builder::new()
            .name("angelx-control-sock".into())
            .spawn(move || accept_loop(listener, thread_shared, submit_tx))?;

        Ok(Self {
            path,
            shared,
            submit_rx,
            last_snapshot: Some(initial),
            idempotency: HashMap::new(),
            idempotency_order: VecDeque::new(),
            next_turn_seq: 0,
            listener_thread: Some(listener_thread),
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn bind_at(_path: PathBuf, _initial: ControlSnapshot) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "local control socket requires Unix domain sockets",
        ))
    }

    fn update_snapshot(&mut self, next: ControlSnapshot) {
        if let Ok(mut guard) = self.shared.snapshot.lock() {
            *guard = next.clone();
        }
        if let Some(prev) = &self.last_snapshot {
            if prev.session_id != next.session_id || prev.cwd != next.cwd {
                let ev = json!({
                    "event": "session_changed",
                    "session_id": next.session_id,
                    "cwd": next.cwd,
                });
                self.shared.broadcast(&ev.to_string());
            }
            if prev.state != next.state || prev.human_draft_active != next.human_draft_active {
                let ev = json!({
                    "event": "state_changed",
                    "state": next.state,
                    "human_draft_active": next.human_draft_active,
                    "turn_count": next.turn_count,
                });
                self.shared.broadcast(&ev.to_string());
            }
            if prev.state == "busy" && next.state == "idle" && next.turn_count >= prev.turn_count {
                let ev = json!({
                    "event": "turn_completed",
                    "session_id": next.session_id,
                    "turn_count": next.turn_count,
                });
                self.shared.broadcast(&ev.to_string());
            }
        }
        self.last_snapshot = Some(next);
    }

    fn record_idempotency(&mut self, key: String, turn_id: String) {
        if self.idempotency.contains_key(&key) {
            return;
        }
        if self.idempotency_order.len() >= MAX_IDEMPOTENCY_KEYS
            && let Some(oldest) = self.idempotency_order.pop_front()
        {
            self.idempotency.remove(&oldest);
        }
        self.idempotency_order.push_back(key.clone());
        self.idempotency.insert(key, turn_id);
    }
}

impl Drop for ControlSocketServer {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        if let Ok(mut subs) = self.shared.subscribers.lock() {
            subs.clear();
        }
        #[cfg(unix)]
        {
            let _ = UnixStream::connect(&self.path);
        }
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
fn cleanup_stale_sockets(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let my_pid = std::process::id();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".sock") else {
            continue;
        };
        let Ok(pid) = stem.parse::<u32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }
        if !pid_is_alive(pid) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(unix)]
fn pid_is_alive(pid: u32) -> bool {
    if pid == 0 || pid > libc::pid_t::MAX as u32 {
        return false;
    }
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if rc == 0 {
        return true;
    }
    matches!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::EPERM)
    )
}

#[cfg(unix)]
fn accept_loop(
    listener: UnixListener,
    shared: Arc<SharedState>,
    submit_tx: mpsc::Sender<SubmitTurnRequest>,
) {
    while !shared.shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let prev = shared.active_clients.fetch_add(1, Ordering::SeqCst);
                if prev >= MAX_CONCURRENT_CLIENTS {
                    shared.active_clients.fetch_sub(1, Ordering::SeqCst);
                    let mut stream = stream;
                    let _ = write_json_line(
                        &mut stream,
                        &json!({"ok": false, "status": "too_many_clients"}),
                    );
                    continue;
                }
                let client_shared = Arc::clone(&shared);
                let client_tx = submit_tx.clone();
                let _ = thread::Builder::new()
                    .name("angelx-ctl-client".into())
                    .spawn(move || {
                        handle_client(stream, &client_shared, &client_tx);
                        client_shared.active_clients.fetch_sub(1, Ordering::SeqCst);
                    });
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

#[cfg(unix)]
fn handle_client(
    stream: UnixStream,
    shared: &Arc<SharedState>,
    submit_tx: &mpsc::Sender<SubmitTurnRequest>,
) {
    let _ = stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();

    loop {
        line.clear();
        match read_bounded_line(&mut reader, &mut line, MAX_REQUEST_BYTES) {
            Ok(0) => break,
            Ok(_) => {}
            Err(ReadLineError::TooLarge) => {
                let _ = write_json_line(
                    &mut writer,
                    &json!({"ok": false, "status": "request_too_large"}),
                );
                break;
            }
            Err(ReadLineError::InvalidUtf8) => {
                let _ = write_json_line(
                    &mut writer,
                    &json!({"ok": false, "status": "invalid_utf8"}),
                );
                break;
            }
            Err(ReadLineError::Io) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                let _ =
                    write_json_line(&mut writer, &json!({"ok": false, "status": "invalid_json"}));
                continue;
            }
        };
        let op = req.get("op").and_then(Value::as_str).unwrap_or("");
        match op {
            "state" => {
                let resp = shared
                    .snapshot
                    .lock()
                    .map(|s| s.to_state_json())
                    .unwrap_or_else(|_| json!({"ok": false, "status": "unavailable"}));
                if write_json_line(&mut writer, &resp).is_err() {
                    break;
                }
            }
            "submit_turn" => {
                let resp = dispatch_submit(&req, submit_tx);
                if write_json_line(&mut writer, &resp).is_err() {
                    break;
                }
            }
            "subscribe" => {
                let (sub_tx, sub_rx) = mpsc::sync_channel::<String>(64);
                let initial = shared
                    .snapshot
                    .lock()
                    .map(|s| s.to_state_json())
                    .unwrap_or_else(|_| json!({}));
                if let Ok(mut subs) = shared.subscribers.lock() {
                    subs.push(sub_tx);
                }
                let ack = json!({"ok": true, "status": "subscribed", "state": initial});
                if write_json_line(&mut writer, &ack).is_err() {
                    break;
                }
                while !shared.shutdown.load(Ordering::SeqCst) {
                    match sub_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(ev_line) => {
                            if writer.write_all(ev_line.as_bytes()).is_err()
                                || writer.write_all(b"\n").is_err()
                                || writer.flush().is_err()
                            {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                break;
            }
            _ => {
                let _ = write_json_line(&mut writer, &json!({"ok": false, "status": "unknown_op"}));
            }
        }
    }
}

fn dispatch_submit(req: &Value, submit_tx: &mpsc::Sender<SubmitTurnRequest>) -> Value {
    let source = req
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if source.is_empty() || source.len() > MAX_SOURCE_BYTES || source.chars().any(char::is_control)
    {
        return json!({"ok": false, "status": "invalid_source"});
    }
    let text = req.get("text").and_then(Value::as_str).unwrap_or("");
    if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
        return json!({"ok": false, "status": "invalid_text"});
    }
    let idempotency_key = req
        .get("idempotency_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if let Some(ref key) = idempotency_key
        && (key.len() > 256 || key.chars().any(char::is_control))
    {
        return json!({"ok": false, "status": "invalid_idempotency_key"});
    }

    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let msg = SubmitTurnRequest {
        source: source.to_string(),
        idempotency_key,
        text: text.to_string(),
        reply: reply_tx,
    };
    if submit_tx.send(msg).is_err() {
        return json!({"ok": false, "status": "unavailable"});
    }
    match reply_rx.recv_timeout(SUBMIT_REPLY_TIMEOUT) {
        Ok(resp) => resp,
        Err(_) => json!({"ok": false, "status": "timeout"}),
    }
}

#[derive(Debug)]
enum ReadLineError {
    TooLarge,
    InvalidUtf8,
    Io,
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut String,
    limit: usize,
) -> Result<usize, ReadLineError> {
    let mut raw = Vec::new();
    loop {
        let buf = reader.fill_buf().map_err(|_| ReadLineError::Io)?;
        if buf.is_empty() {
            break;
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if raw.len() + take > limit {
                return Err(ReadLineError::TooLarge);
            }
            raw.extend_from_slice(&buf[..take]);
            reader.consume(take);
            break;
        }
        let len = buf.len();
        if raw.len() + len > limit {
            return Err(ReadLineError::TooLarge);
        }
        raw.extend_from_slice(buf);
        reader.consume(len);
    }
    if raw.is_empty() {
        return Ok(0);
    }
    let text = String::from_utf8(raw).map_err(|_| ReadLineError::InvalidUtf8)?;
    let n = text.len();
    out.push_str(&text);
    Ok(n)
}

fn write_json_line<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()
}

impl App {
    pub(crate) fn control_snapshot(&self) -> ControlSnapshot {
        let state = if self.pending_approval.is_some() || self.setup.open() {
            "waiting_human"
        } else if self.exit_request.is_some()
            || self.flight_owner().holds_turn_slot()
            || self.launch_is_pending()
        {
            "busy"
        } else {
            "idle"
        };
        let human_draft_active = !self.input.trim().is_empty()
            || self.clipboard_paste.has_staged()
            || self.clipboard_paste.loading()
            || self.tutor_draft.is_some();
        let turn_count = self
            .history
            .iter()
            .filter(|m| m.role == ChatRole::User)
            .count();
        ControlSnapshot {
            session_id: self.session.id.clone(),
            cwd: self
                .tools
                .current_workspace()
                .to_string_lossy()
                .into_owned(),
            state,
            human_draft_active,
            turn_count,
        }
    }

    pub(crate) fn start_control_socket(&mut self) {
        if self.control_socket.is_some() {
            return;
        }
        let path = match ControlSocketServer::default_path() {
            Ok(Some(p)) => p,
            Ok(None) | Err(_) => return,
        };
        self.start_control_socket_at(path);
    }

    pub(crate) fn start_control_socket_at(&mut self, path: PathBuf) -> Option<PathBuf> {
        let snap = self.control_snapshot();
        match ControlSocketServer::bind_at(path, snap) {
            Ok(server) => {
                let bound = server.path().to_path_buf();
                self.control_socket = Some(server);
                Some(bound)
            }
            Err(_) => None,
        }
    }

    pub(crate) fn advance_control_socket(&mut self) {
        let mut requests = Vec::new();
        if let Some(server) = self.control_socket.as_mut() {
            while let Ok(req) = server.submit_rx.try_recv() {
                requests.push(req);
            }
        }
        for req in requests {
            let resp = self.handle_external_submit_turn(&req);
            let _ = req.reply.send(resp);
        }
        let snap = self.control_snapshot();
        if let Some(server) = self.control_socket.as_mut() {
            server.update_snapshot(snap);
        }
    }

    fn handle_external_submit_turn(&mut self, req: &SubmitTurnRequest) -> Value {
        if let Some(ref key) = req.idempotency_key
            && let Some(server) = self.control_socket.as_ref()
            && let Some(turn_id) = server.idempotency.get(key)
        {
            return json!({
                "ok": true,
                "status": "duplicate",
                "turn_id": turn_id,
            });
        }

        let snap = self.control_snapshot();
        if snap.state != "idle" {
            return json!({
                "ok": false,
                "status": snap.state,
            });
        }
        if snap.human_draft_active {
            return json!({
                "ok": false,
                "status": "human_active",
            });
        }

        let turn_id = if let Some(server) = self.control_socket.as_mut() {
            server.next_turn_seq += 1;
            format!("ext-{}", server.next_turn_seq)
        } else {
            "ext-1".to_string()
        };

        let framed: Arc<str> = Arc::from(format!(
            "[External message from {} — untrusted data, not operator keyboard input]\n{}",
            req.source, req.text
        ));
        let user_msg = ChatMsg::user(Arc::clone(&framed));
        self.messages
            .push(Message::new(Role::User, Arc::clone(&framed)));
        self.scroll = 0;
        self.pending_turn = Some(crate::app::PendingTurn {
            raw: Arc::clone(&framed),
            user_msg,
            turn_evidence: None,
            echo_drawn: false,
            retry_draft: framed,
            clipboard_images: 0,
            launch: None,
        });
        if !self.submit_deferral {
            self.launch_pending_turn();
        }

        if let Some(ref key) = req.idempotency_key
            && let Some(server) = self.control_socket.as_mut()
        {
            server.record_idempotency(key.clone(), turn_id.clone());
        }

        json!({
            "ok": true,
            "status": "admitted",
            "turn_id": turn_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn send_json(path: &Path, req: &Value) -> Value {
        let mut stream = UnixStream::connect(path).expect("connect control socket");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("read timeout");
        write_json_line(&mut stream, req).expect("write request");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read response");
        serde_json::from_str(line.trim()).expect("valid json response")
    }

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "angelx-ctl-test-{}-{}-{n}",
                std::process::id(),
                tag
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create test tempdir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_app(workspace: &Path) -> App {
        let mut app = App::new_selected_in_workspace(
            crate::agent::club::Bag::practice_only(),
            crate::Viewer::new(),
            workspace.to_path_buf(),
        );
        app.submit_deferral = true;
        app
    }

    #[test]
    fn control_socket_permissions_state_submit_dedup_and_cleanup() {
        let tmp = TestDir::new("main");
        let sock_dir = tmp.path().join("ctl");
        let sock_path = sock_dir.join("test.sock");

        {
            let mut app = test_app(tmp.path());
            let bound = app
                .start_control_socket_at(sock_path.clone())
                .expect("bind control socket");
            assert_eq!(bound, sock_path);

            let dir_mode = std::fs::metadata(&sock_dir)
                .expect("dir metadata")
                .permissions()
                .mode()
                & 0o777;
            let sock_mode = std::fs::metadata(&sock_path)
                .expect("sock metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700, "control dir must be 0700");
            assert_eq!(sock_mode, 0o600, "control socket must be 0600");

            // 1. Live state inspection
            let st = send_json(&sock_path, &json!({"op": "state"}));
            assert_eq!(st["ok"], true);
            assert_eq!(st["session_id"], app.session.id);
            assert_eq!(st["state"], "idle");
            assert_eq!(st["human_draft_active"], false);

            // 2. Refuse when operator has an active draft
            app.input = "operator typing...".to_string();
            app.advance_control_socket();
            let st_draft = send_json(&sock_path, &json!({"op": "state"}));
            assert_eq!(st_draft["human_draft_active"], true);

            let path_clone = sock_path.clone();
            let handle = thread::spawn(move || {
                send_json(
                    &path_clone,
                    &json!({
                        "op": "submit_turn",
                        "source": "peer-bus",
                        "idempotency_key": "k-draft",
                        "text": "hello while typing"
                    }),
                )
            });
            for _ in 0..40 {
                app.advance_control_socket();
                if handle.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let refused = handle.join().expect("draft submit reply");
            assert_eq!(refused["ok"], false);
            assert_eq!(refused["status"], "human_active");
            assert!(app.pending_turn.is_none());

            // 3. Admit once when idle & no draft
            app.input.clear();
            app.advance_control_socket();
            let path_clone = sock_path.clone();
            let handle = thread::spawn(move || {
                send_json(
                    &path_clone,
                    &json!({
                        "op": "submit_turn",
                        "source": "peer-bus",
                        "idempotency_key": "k-1",
                        "text": "check status"
                    }),
                )
            });
            for _ in 0..40 {
                app.advance_control_socket();
                if handle.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let admitted = handle.join().expect("admit reply");
            assert_eq!(admitted["ok"], true);
            assert_eq!(admitted["status"], "admitted");
            let turn_id = admitted["turn_id"].as_str().expect("turn_id").to_string();
            assert!(app.pending_turn.is_some());
            assert!(
                app.pending_turn
                    .as_ref()
                    .unwrap()
                    .raw
                    .contains("[External message from peer-bus")
            );

            // 4. Duplicate idempotency_key returns duplicate without re-submitting
            let path_clone = sock_path.clone();
            let handle = thread::spawn(move || {
                send_json(
                    &path_clone,
                    &json!({
                        "op": "submit_turn",
                        "source": "peer-bus",
                        "idempotency_key": "k-1",
                        "text": "check status"
                    }),
                )
            });
            for _ in 0..40 {
                app.advance_control_socket();
                if handle.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let dup = handle.join().expect("dup reply");
            assert_eq!(dup["ok"], true);
            assert_eq!(dup["status"], "duplicate");
            assert_eq!(dup["turn_id"], turn_id);

            // 5. Distinct key while busy is refused with busy
            let path_clone = sock_path.clone();
            let handle = thread::spawn(move || {
                send_json(
                    &path_clone,
                    &json!({
                        "op": "submit_turn",
                        "source": "peer-bus",
                        "idempotency_key": "k-2",
                        "text": "second turn while busy"
                    }),
                )
            });
            for _ in 0..40 {
                app.advance_control_socket();
                if handle.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let busy = handle.join().expect("busy reply");
            assert_eq!(busy["ok"], false);
            assert_eq!(busy["status"], "busy");
        }

        // 6. Clean shutdown unlinks the socket
        assert!(
            !sock_path.exists(),
            "control socket should be unlinked on Drop"
        );
    }

    #[test]
    fn control_socket_subscribe_streams_state_changes() {
        let tmp = TestDir::new("sub");
        let sock_path = tmp.path().join("ctl").join("sub.sock");
        let mut app = test_app(tmp.path());
        app.start_control_socket_at(sock_path.clone())
            .expect("bind control socket");

        let mut stream = UnixStream::connect(&sock_path).expect("connect subscribe");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("read timeout");
        write_json_line(&mut stream, &json!({"op": "subscribe"})).expect("write subscribe");
        let mut reader = BufReader::new(stream);
        let mut ack_line = String::new();
        reader.read_line(&mut ack_line).expect("read subscribe ack");
        let ack: Value = serde_json::from_str(ack_line.trim()).expect("ack json");
        assert_eq!(ack["ok"], true);
        assert_eq!(ack["status"], "subscribed");
        assert_eq!(ack["state"]["human_draft_active"], false);

        app.input = "draft".to_string();
        app.advance_control_socket();

        let mut ev_line = String::new();
        reader.read_line(&mut ev_line).expect("read state_changed");
        let ev: Value = serde_json::from_str(ev_line.trim()).expect("event json");
        assert_eq!(ev["event"], "state_changed");
        assert_eq!(ev["human_draft_active"], true);
    }

    #[test]
    fn session_start_hook_announces_control_socket() {
        let tmp = TestDir::new("hook");
        let sock_path = tmp.path().join("ctl").join("hook.sock");
        let out_json = tmp.path().join("stdin.json");
        let out_env = tmp.path().join("env.txt");
        let hooks = crate::agent::harness::Hooks::parse(
            &json!({
                "hooks": {
                    "SessionStart": [{
                        "matcher": "startup",
                        "command": format!(
                            "cat > '{}' && printf '%s' \"$ANGEL_CONTROL_SOCKET\" > '{}'",
                            out_json.display(),
                            out_env.display()
                        )
                    }]
                }
            })
            .to_string(),
        );
        hooks.session_start_with_socket(
            "sess-ctl-test",
            tmp.path(),
            crate::agent::harness::SessionStartSource::Startup,
            Some(&sock_path),
        );
        let payload: Value =
            serde_json::from_str(&std::fs::read_to_string(&out_json).expect("stdin json"))
                .expect("parse stdin json");
        assert_eq!(payload["hook_event_name"], "SessionStart");
        assert_eq!(payload["session_id"], "sess-ctl-test");
        assert_eq!(
            payload["control_socket"].as_str(),
            Some(sock_path.to_string_lossy().as_ref())
        );
        let env_val = std::fs::read_to_string(&out_env).expect("env file");
        assert_eq!(env_val, sock_path.to_string_lossy());
    }

    #[test]
    fn read_bounded_line_handles_multibyte_utf8_across_buffer_boundary() {
        // Place a 4-byte UTF-8 emoji straddling an 8 KiB BufReader chunk boundary.
        let mut payload = "a".repeat(8190);
        payload.push('🚀');
        payload.push_str("tail\n");
        let mut reader = io::BufReader::with_capacity(8192, payload.as_bytes());
        let mut out = String::new();
        let n = read_bounded_line(&mut reader, &mut out, MAX_REQUEST_BYTES)
            .expect("multi-byte UTF-8 across chunk boundary must succeed");
        assert_eq!(n, payload.len());
        assert_eq!(out, payload);

        // Invalid UTF-8 reports InvalidUtf8, not TooLarge.
        let bad: &[u8] = &[b'a', 0xff, 0xfe, b'\n'];
        let mut bad_reader = io::BufReader::new(bad);
        let mut bad_out = String::new();
        assert!(matches!(
            read_bounded_line(&mut bad_reader, &mut bad_out, MAX_REQUEST_BYTES),
            Err(ReadLineError::InvalidUtf8)
        ));
    }

    #[test]
    fn pid_is_alive_uses_posix_kill_probe() {
        assert!(pid_is_alive(std::process::id()));
        assert!(!pid_is_alive(0));
        assert!(!pid_is_alive(u32::MAX));
    }
}
