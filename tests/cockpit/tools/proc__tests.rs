use super::*;

struct TemporaryLogStore(PathBuf);

impl TemporaryLogStore {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "angel-proc-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        Self(std::fs::canonicalize(root).unwrap())
    }
}

impl Drop for TemporaryLogStore {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct TestProcStore {
    root: TemporaryLogStore,
    saved: Vec<(&'static str, Option<OsString>)>,
    _env_lock: std::sync::MutexGuard<'static, ()>,
}

impl TestProcStore {
    fn new() -> Self {
        let env_lock = crate::tests::env_lock();
        let root = TemporaryLogStore::new("lifecycle");
        let saved = ["ANGEL_PROC_DIR", "ANGEL_PROC_RECEIPTS"]
            .into_iter()
            .map(|key| (key, std::env::var_os(key)))
            .collect();
        unsafe {
            std::env::set_var("ANGEL_PROC_DIR", root.0.join("process-store"));
            std::env::set_var("ANGEL_PROC_RECEIPTS", "1");
        }
        Self {
            root,
            saved,
            _env_lock: env_lock,
        }
    }

    fn runner(&self) -> ProcRunTool {
        ProcRunTool::in_dir(self.root.0.clone())
    }
}

impl Drop for TestProcStore {
    fn drop(&mut self) {
        if let Ok(mut procs) = table().lock() {
            let ids: Vec<_> = procs
                .iter()
                .filter(|(_, entry)| entry.project_root == self.root.0)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(mut entry) = procs.remove(&id)
                    && matches!(entry.child.try_wait(), Ok(None))
                {
                    unsafe { libc::killpg(entry.pid as libc::pid_t, libc::SIGKILL) };
                    let _ = entry.child.kill();
                    let _ = entry.child.wait();
                }
            }
        }
        for receipt in load_receipts() {
            if receipt.project_root == self.root.0 && receipt_alive(&receipt) {
                unsafe {
                    libc::killpg(receipt.pgid, libc::SIGKILL);
                    libc::waitpid(receipt.pid as libc::pid_t, std::ptr::null_mut(), 0);
                }
            }
        }
        if let Ok(mut notices) = completion_notices().lock() {
            notices.remove(&self.root.0);
        }
        for (key, value) in &self.saved {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

#[test]
fn completed_child_reaped_without_status_and_terminal_receipt_survives_restart() {
    let _env_lock = crate::tests::env_lock();
    struct RestoreEnv(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(key, value),
                        None => std::env::remove_var(key),
                    }
                }
            }
        }
    }
    let _restore = RestoreEnv(
        ["ANGEL_PROC_DIR", "ANGEL_PROC_RECEIPTS"]
            .into_iter()
            .map(|key| (key, std::env::var_os(key)))
            .collect(),
    );
    let root = std::env::temp_dir().join(format!(
        "angel-proc-completion-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    unsafe {
        std::env::set_var("ANGEL_PROC_DIR", root.join("process-store"));
        std::env::set_var("ANGEL_PROC_RECEIPTS", "1");
    }
    let run = ProcRunTool::in_dir(root.clone());
    let out = run
        .call(&serde_json::json!({
            "command": "printf 'SAT: no UNSAT proof at this m\\n'; exit 2",
            "name": "sat-proof"
        }))
        .unwrap();
    let (id, pid) = parse_handle(&out);
    let foreign = root.join("different-project");
    let deadline = Instant::now() + Duration::from_secs(5);
    let completion = loop {
        assert!(take_completions(&foreign, 8).is_empty());
        if let Some(notice) = take_completions(&root, 8).into_iter().find(|n| n.id == id) {
            break notice;
        }
        assert!(
            Instant::now() < deadline,
            "no independent completion notification"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(completion.exit_code, Some(2));
    assert_eq!(completion.state, "exited 2");
    assert!(completion.message().contains("not benchmark acceptance"));
    assert!(
        take_completions(&root, 8).is_empty(),
        "completion must be one-shot"
    );
    #[cfg(target_os = "linux")]
    assert!(
        proc_stat_fields(pid).is_none(),
        "child must be reaped without proc_status"
    );
    let terminal = completion.receipt.as_ref().expect("durable receipt path");
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(terminal).unwrap()).unwrap();
    assert_eq!(stored["exit_code"], 2);
    assert_eq!(stored["acceptance"], "unverified");
    assert_eq!(stored["status"], "Failed");
    assert_eq!(stored["verification"], "Failed");
    assert!(!receipts_dir().join(format!("{id}-{pid}.json")).exists());
    table().lock().unwrap().remove(&id);
    for _ in 0..2 {
        let status = ProcStatusTool::new(root.clone())
            .call(&serde_json::json!({"id":id}))
            .expect_err("a retained nonzero exit must remain a failed tool receipt");
        assert!(
            status.contains("exited 2 (retained terminal receipt)"),
            "{status}"
        );
        assert!(!status.contains("vanished"), "{status}");
    }
    assert!(
        ProcStatusTool::new(foreign)
            .call(&serde_json::json!({"id":id}))
            .is_err()
    );
    let stopped = ProcStopTool::new(root.clone())
        .call(&serde_json::json!({"id":id}))
        .unwrap();
    assert!(stopped.contains("already exited 2"), "{stopped}");
    assert!(
        terminal.exists(),
        "query and stop must preserve terminal evidence"
    );
    remove_receipt(terminal);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn completion_queue_backpressure_does_not_evict_other_results() {
    let mut notices = BTreeMap::new();
    let completion = ProcCompletion {
        id: 1,
        name: "proof".into(),
        state: "exited 2".into(),
        exit_code: Some(2),
        log: "proof.log".into(),
        receipt: None,
        persistence_error: None,
    };
    let first = Path::new("/project-0");
    for project in 0..8 {
        let workspace = PathBuf::from(format!("/project-{project}"));
        for _ in 0..COMPLETION_NOTICES_PER_PROJECT {
            assert!(enqueue_completion_into(
                &mut notices,
                &workspace,
                &completion
            ));
        }
    }
    assert!(!enqueue_completion_into(&mut notices, first, &completion));
    assert!(!enqueue_completion_into(
        &mut notices,
        Path::new("/new-project"),
        &completion
    ));
    assert_eq!(
        notices.values().map(VecDeque::len).sum::<usize>(),
        COMPLETION_NOTICES_TOTAL
    );
    notices.get_mut(first).unwrap().pop_front();
    assert!(enqueue_completion_into(&mut notices, first, &completion));
    assert_eq!(
        notices.len(),
        8,
        "full queues must not evict or create another project"
    );
}

#[test]
fn sanitize_name_strips_shell_junk() {
    assert_eq!(sanitize_name("vllm serve ../x"), "vllm-serve----x");
    assert_eq!(sanitize_name("  "), "proc");
    assert_eq!(sanitize_name("llama-server"), "llama-server");
    assert!(sanitize_name(&"x".repeat(100)).len() <= 24);
}

#[test]
fn tail_lines_takes_the_end() {
    assert_eq!(tail_lines("a\nb\nc\nd", 2), "c\nd");
    assert_eq!(tail_lines("a", 5), "a");
    assert_eq!(tail_lines("", 5), "");
}

#[test]
fn rotating_log_retains_exactly_two_bounded_segments() {
    let store = TemporaryLogStore::new("rotate");
    let dir = store.0.clone();
    let path = dir.join("service.log");
    let mut log = RotatingLog::new(path.clone(), 64).unwrap();
    log.append(b"first-line-aaaaaaaaaaaaaaaaaaaa\n").unwrap();
    log.append(b"second-line-bbbbbbbbbbbbbbbbbbb\n").unwrap();
    log.append(b"third-line-cccccccccccccccccccc\n").unwrap();
    let rotated = rotated_log_path(&path);
    assert!(rotated.exists());
    assert!(std::fs::metadata(&path).unwrap().len() <= 32);
    assert!(std::fs::metadata(&rotated).unwrap().len() <= 32);
    assert!(
        std::fs::metadata(&path).unwrap().len() + std::fs::metadata(&rotated).unwrap().len() <= 64
    );
    let tail = read_log_tail(&path, 10);
    assert!(
        tail.contains("second-line") || tail.contains("third-line"),
        "{tail}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn private_rotating_log_creates_and_rotates_owner_only_files() {
    let store = TemporaryLogStore::new("private-modes");
    let directory = store.0.join("new-store/project");
    let path = directory.join("service.log");
    let mut log = RotatingLog::new(path.clone(), 16).unwrap();
    let original = std::fs::metadata(&path).unwrap().ino();
    assert_eq!(std::fs::metadata(&directory).unwrap().mode() & 0o777, 0o700);
    assert_eq!(
        std::fs::metadata(directory.parent().unwrap())
            .unwrap()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    log.append(b"1234").unwrap();
    log.append(b"5678").unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().ino(), original);
    log.append(b"next").unwrap();
    assert_eq!(std::fs::read(rotated_log_path(&path)).unwrap(), b"12345678");
    assert_eq!(std::fs::read(&path).unwrap(), b"next");
    for candidate in [&path, &rotated_log_path(&path)] {
        let info = std::fs::metadata(candidate).unwrap();
        assert_eq!(info.mode() & 0o777, 0o600);
        assert_eq!(info.uid(), unsafe { libc::geteuid() });
        assert_eq!(info.nlink(), 1);
    }
    log.append(b"again").unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::metadata(rotated_log_path(&path)).unwrap().mode() & 0o777,
        0o600
    );
    let existing = store.0.join("configured-parent");
    std::fs::create_dir(&existing).unwrap();
    std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o750)).unwrap();
    let _log = RotatingLog::new(existing.join("existing-parent.log"), 8).unwrap();
    assert_eq!(std::fs::metadata(existing).unwrap().mode() & 0o777, 0o750);
}

#[test]
fn private_rotating_log_rejects_existing_files_and_symlink_ancestors() {
    use std::os::unix::fs::symlink;
    let store = TemporaryLogStore::new("private-create");
    let outside = store.0.join("outside.txt");
    std::fs::write(&outside, b"do not truncate").unwrap();
    let link = store.0.join("linked.log");
    symlink(&outside, &link).unwrap();
    assert!(RotatingLog::new(link, 64).is_err());
    let hardlink = store.0.join("hardlinked.log");
    std::fs::hard_link(&outside, &hardlink).unwrap();
    assert!(RotatingLog::new(hardlink, 64).is_err());
    assert!(RotatingLog::new(outside.clone(), 64).is_err());
    assert_eq!(std::fs::read(&outside).unwrap(), b"do not truncate");
    let target = store.0.join("target");
    std::fs::create_dir(&target).unwrap();
    let alias = store.0.join("alias");
    symlink(&target, &alias).unwrap();
    assert!(RotatingLog::new(alias.join("nested/service.log"), 64).is_err());
    assert!(std::fs::read_dir(target).unwrap().next().is_none());
}

#[test]
fn private_rotating_log_rejects_append_and_rotation_substitutions() {
    use std::os::unix::fs::symlink;
    let store = TemporaryLogStore::new("private-substitution");
    let outside = store.0.join("outside.txt");
    std::fs::write(&outside, b"outside data").unwrap();
    let path = store.0.join("service.log");
    let mut log = RotatingLog::new(path.clone(), 8).unwrap();
    log.append(b"abcd").unwrap();
    std::fs::remove_file(&path).unwrap();
    symlink(&outside, &path).unwrap();
    assert!(log.append(b"more").is_err());
    assert_eq!(read_log_tail(&path, 10), "(log unreadable)");
    let path = store.0.join("rotation.log");
    let mut log = RotatingLog::new(path.clone(), 8).unwrap();
    log.append(b"abcd").unwrap();
    symlink(&outside, rotated_log_path(&path)).unwrap();
    assert!(log.append(b"more").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"abcd");
    let path = store.0.join("hardlink.log");
    let mut log = RotatingLog::new(path.clone(), 8).unwrap();
    log.append(b"abcd").unwrap();
    std::fs::hard_link(&path, store.0.join("second-name")).unwrap();
    assert!(log.append(b"more").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"abcd");
    assert_eq!(std::fs::read(outside).unwrap(), b"outside data");
}

#[test]
fn private_rotating_log_parent_swap_stays_on_pinned_directory() {
    use std::os::unix::fs::symlink;
    let store = TemporaryLogStore::new("private-parent");
    let parent = store.0.join("logs");
    let path = parent.join("service.log");
    let mut log = RotatingLog::new(path.clone(), 8).unwrap();
    log.append(b"abcd").unwrap();
    let retained = store.0.join("retained");
    std::fs::rename(&parent, &retained).unwrap();
    let outside = store.0.join("outside");
    std::fs::create_dir(&outside).unwrap();
    symlink(&outside, &parent).unwrap();
    log.append(b"next").unwrap();
    assert_eq!(
        std::fs::read(retained.join("service.log")).unwrap(),
        b"next"
    );
    assert_eq!(
        std::fs::read(retained.join("service.log.1")).unwrap(),
        b"abcd"
    );
    assert!(std::fs::read_dir(outside).unwrap().next().is_none());
    assert_eq!(read_log_tail(&path, 10), "(log unreadable)");
}

#[test]
fn log_pump_drains_after_log_write_failure() {
    struct CountingReader {
        remaining: usize,
        consumed: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Read for CountingReader {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            let read = bytes.len().min(self.remaining);
            bytes[..read].fill(b'x');
            self.remaining -= read;
            self.consumed.fetch_add(read, Ordering::Relaxed);
            Ok(read)
        }
    }

    let store = TemporaryLogStore::new("drain-failure");
    let dir = store.0.clone();
    let path = dir.join("service.log");
    let log = Arc::new(Mutex::new(RotatingLog::new(path.clone(), 64).unwrap()));

    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let total = 3 * 16 * 1024 + 7;
    let consumed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let warning = Arc::new(Mutex::new(None));
    pump_log(
        CountingReader {
            remaining: total,
            consumed: Arc::clone(&consumed),
        },
        log,
        Arc::clone(&warning),
        "stdout",
        None,
    );

    assert_eq!(consumed.load(Ordering::Relaxed), total);
    let warning = warning.lock().unwrap().clone().expect("log warning");
    assert!(warning.contains("stdout log write failed"), "{warning}");
}

fn assert_owned_kill_receipt(reason: &str) {
    let fixture = TestProcStore::new();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let owner = &cancel as *const _ as usize;
    let args = serde_json::json!({"command":"sleep 300", "name":"kill-receipt"});
    let result = fixture
        .runner()
        .call_with_cancel(&args, Some(&cancel))
        .unwrap();
    let (id, pid) = parse_handle(&result);
    crate::agent::harness::note_tool_outcome(
        1,
        "proc_run",
        &args,
        &result,
        "ok",
        false,
        None,
        None,
        None,
        result.len(),
    );
    stop_owned_for(owner, reason);
    let kills = take_owned_kills(owner);
    assert_eq!(kills.len(), 1);
    assert_eq!(kills[0].0, id);
    assert_eq!(kills[0].1.reason, reason);
    assert_eq!(kills[0].1.owner, "turn_owner");
    assert_eq!(kills[0].1.signal, Some(libc::SIGTERM));
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
    assert!(
        take_owned_kills(owner).is_empty(),
        "owner identity released"
    );
    crate::agent::harness::note_proc_kills(&kills);
    let ledger = crate::agent::harness::tool_ledger_snapshot();
    let entry = ledger.iter().find(|entry| entry["proc_id"] == id).unwrap();
    assert_eq!(entry["status"], "killed");
    assert_eq!(entry["kill"]["reason"], reason);
    let terminal: Value = serde_json::from_slice(
        &std::fs::read(
            proc_dir()
                .join("completions")
                .join(format!("{id}-{pid}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(terminal["kill"], entry["kill"]);
    eprintln!(
        "LIFECYCLE_PROC_KILL reason={reason} signal=15 owner=turn_owner ledger=killed reaped=true"
    );
}

#[test]
fn lifecycle_deadline_owner_transfer_survives_nested_unwind_and_terminal_kill() {
    let fixture = TestProcStore::new();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let owner = &cancel as *const _ as usize;
    for terminal in [false, true] {
        let mut handle = None;
        let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::agent::harness::with_turn_deadline_cancel(
                &cancel,
                Some(Instant::now() + Duration::from_secs(60)),
                |outer| {
                    crate::agent::harness::with_turn_deadline_cancel(
                        outer,
                        Some(Instant::now() + Duration::from_secs(60)),
                        |inner| {
                            let result = fixture
                                .runner()
                                .call_with_cancel(
                                    &serde_json::json!({"command":"sleep 300"}),
                                    Some(inner),
                                )
                                .unwrap();
                            handle = Some(parse_handle(&result));
                            if terminal {
                                stop_owned_for(inner as *const _ as usize, "deadline");
                            }
                            panic!("fixture unwinds after launch");
                        },
                    )
                },
            );
        }));
        assert!(unwind.is_err());
        let (id, pid) = handle.unwrap();
        assert_eq!(table().lock().unwrap().get(&id).unwrap().owner, owner);
        stop_owned_for(owner, "owner_reap");
        let kills = take_owned_kills(owner);
        assert_eq!(kills.len(), 1);
        assert_eq!(kills[0].0, id);
        assert_eq!(
            kills[0].1.reason,
            if terminal { "deadline" } else { "owner_reap" }
        );
        assert!(!Path::new(&format!("/proc/{pid}")).exists());
    }
}

#[test]
fn task_call_budget_leaves_background_proc_running() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let fixture = TestProcStore::new();
    let _task = crate::tests::TestEnvGuard::set("ANGEL_TASK_ACTIVE", "1");
    let _budget = crate::tests::TestEnvGuard::set("ANGEL_TASK_CALL_TIMEOUT_SECS", "1");
    let mut registry = ToolRegistry::new();
    registry.set_workspace(fixture.root.0.clone());
    registry.register(Box::new(fixture.runner()));
    let result = registry
        .dispatch_with_cancel(
            "proc_run",
            &serde_json::json!({
                "command": "sleep 2; printf done > survived-cap; sleep 30",
                "name": "foreground-cap-exemption",
            }),
            None,
        )
        .unwrap();
    let (id, _) = parse_handle(&result);
    let deadline = Instant::now() + Duration::from_secs(8);
    while !fixture.root.0.join("survived-cap").exists() {
        assert!(
            Instant::now() < deadline,
            "background job did not survive the foreground cap"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        table().lock().unwrap().get_mut(&id).unwrap().state(),
        "running"
    );
    ProcStopTool::new(fixture.root.0.clone())
        .call(&serde_json::json!({"id": id}))
        .unwrap();
    assert_ne!(
        table().lock().unwrap().get_mut(&id).unwrap().state(),
        "running"
    );
}

#[test]
fn successful_turn_keeps_background_job_until_explicit_stop() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    use crate::agent::club::{ChatMsg, Club, ClubReply, ToolCall};
    use std::sync::atomic::AtomicBool;
    let fixture = TestProcStore::new();
    let _advisor = crate::tests::TestEnvGuard::set("ANGEL_ADVISOR", "0");
    let _skills = crate::tests::TestEnvGuard::set("ANGEL_SKILL_HINT", "0");
    let _relentless = crate::tests::TestEnvGuard::set("ANGEL_RELENTLESS_EXECUTION", "0");
    struct ServiceClub(AtomicBool);
    impl Club for ServiceClub {
        fn label(&self) -> &str {
            "service-lifecycle"
        }
        fn respond(&self, _: &str) -> Result<String, String> {
            Ok("The service is running.".into())
        }
        fn chat(&self, _: &[ChatMsg], _: &[ToolDef]) -> Result<ClubReply, String> {
            if self.0.swap(true, Ordering::SeqCst) {
                Ok(ClubReply::Text("The service is running.".into()))
            } else {
                Ok(ClubReply::Calls(vec![ToolCall {
                    id: "start-service".into(),
                    name: "proc_run".into(),
                    args: serde_json::json!({"command":"sleep 300", "name":"service"}),
                }]))
            }
        }
    }
    let mut registry = ToolRegistry::new();
    registry.set_workspace(fixture.root.0.clone());
    registry.register(Box::new(fixture.runner()));
    let (events, _received) = std::sync::mpsc::channel();
    let answer = crate::agent::harness::run_turn(
        &ServiceClub(AtomicBool::new(false)),
        &registry,
        &mut vec![ChatMsg::user("Start a background service in this cockpit.")],
        &AtomicBool::new(false),
        Some(4),
        &events,
    )
    .unwrap();
    assert!(answer.contains("service is running"));
    let id = {
        let mut procs = table().lock().unwrap();
        let (id, entry) = procs
            .iter_mut()
            .find(|(_, entry)| entry.project_root == fixture.root.0)
            .expect("the turn started its service");
        assert_eq!(
            entry.state(),
            "running",
            "an answer must not kill the service"
        );
        assert_eq!(entry.owner, 0, "release the expired turn identity");
        *id
    };
    ProcStopTool::new(fixture.root.0.clone())
        .call(&serde_json::json!({"id":id}))
        .unwrap();
    assert_ne!(
        table().lock().unwrap().get_mut(&id).unwrap().state(),
        "running"
    );
}

#[test]
fn lifecycle_proc_turn_cancel_receipt() {
    assert_owned_kill_receipt("cancelled");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "subprocess fixture invoked by its parent test"]
fn proc_setup_cancel_fixture() {
    use crate::agent::process_test_support::{FixtureCleanup, ServiceFixture};
    use std::sync::atomic::AtomicBool;

    let root = std::env::var_os("ANGEL_T_PROC_SETUP_CANCEL")
        .expect("subprocess fixture requires its parent test");
    let _cleanup = FixtureCleanup::new();
    let fixture = TestProcStore::new();
    let helper = Path::new(&root).join("finite-helper.py");
    let _helper =
        crate::tests::TestEnvGuard::set("ANGEL_T_SANDBOX_HELPER", helper.to_str().unwrap());
    for mode in ["finite", "wrapper"] {
        let marker = Path::new(&root).join(format!("{mode}.pid"));
        std::fs::write(
            &helper,
            format!(
                r#"#!/usr/bin/python3
import os, signal, time
pids = [os.getpid()]
if {wrapper}:
    read_fd, write_fd = os.pipe()
    descendant = os.fork()
    if descendant == 0:
        os.close(read_fd)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        os.write(write_fd, b'ready')
        os.close(write_fd)
        time.sleep(30)
        os._exit(0)
    os.close(write_fd)
    os.read(read_fd, 5)
    os.close(read_fd)
    pids.append(descendant)
with open({marker}, 'w') as receipt:
    receipt.write(' '.join(map(str, pids)))
time.sleep(0.8)
"#,
                wrapper = if mode == "wrapper" { "True" } else { "False" },
                marker = serde_json::to_string(marker.to_str().unwrap()).unwrap()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let cancel = AtomicBool::new(false);
        let (result, elapsed) = std::thread::scope(|scope| {
            let setter = scope.spawn(|| {
                let ready = Instant::now() + Duration::from_secs(2);
                while !marker.exists() {
                    assert!(Instant::now() < ready, "finite helper did not start");
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(50));
                cancel.store(true, Ordering::Release);
            });
            let started = Instant::now();
            let result = fixture.runner().call_with_cancel(
                &serde_json::json!({"command": "printf unused", "name": "cancel-during-setup"}),
                Some(&cancel),
            );
            let elapsed = started.elapsed();
            setter.join().unwrap();
            (result, elapsed)
        });
        let pids = std::fs::read_to_string(marker)
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse::<i32>().unwrap())
            .collect::<Vec<_>>();
        eprintln!(
            "proc public setup cancel {mode}: cancel50ms after start elapsed={elapsed:?} result={result:?} pids={pids:?}"
        );
        for pid in pids {
            ServiceFixture::assert_reaped(pid);
        }
        assert!(elapsed < Duration::from_millis(400), "{mode}: {elapsed:?}");
        assert!(result.unwrap_err().contains("cancelled"));
        assert!(
            table()
                .lock()
                .unwrap()
                .values()
                .all(|entry| entry.project_root != fixture.root.0),
            "cancelled setup must not publish a background handle"
        );
        assert!(
            load_receipts()
                .iter()
                .all(|receipt| receipt.project_root != fixture.root.0)
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn proc_run_observes_cancellation_during_helper_setup() {
    crate::agent::process_test_support::isolated_fixture(
        &format!(
            "{}::proc_setup_cancel_fixture",
            module_path!().split_once("::").unwrap().1
        ),
        "ANGEL_T_PROC_SETUP_CANCEL",
    );
}

#[test]
fn lifecycle_proc_deadline_receipt() {
    assert_owned_kill_receipt("deadline");
}

#[test]
fn lifecycle_proc_idle_receipt() {
    assert_owned_kill_receipt("tool_idle");
}

#[test]
fn lifecycle_proc_owner_reap_receipt() {
    assert_owned_kill_receipt("owner_reap");
}

#[test]
fn lifecycle_turn_end_stops_only_owned_proc_jobs() {
    let fixture = TestProcStore::new();
    let runner = fixture.runner();
    let cancel_a = std::sync::atomic::AtomicBool::new(false);
    let cancel_b = std::sync::atomic::AtomicBool::new(false);
    let a = runner
        .call_with_cancel(
            &serde_json::json!({"command":"sleep 300", "name":"owned-a"}),
            Some(&cancel_a),
        )
        .unwrap();
    let b = runner
        .call_with_cancel(
            &serde_json::json!({"command":"sleep 300", "name":"owned-b"}),
            Some(&cancel_b),
        )
        .unwrap();
    let (a_id, a_pid) = parse_handle(&a);
    let (b_id, _) = parse_handle(&b);
    stop_owned(&cancel_a as *const _ as usize);
    assert!(
        !Path::new(&format!("/proc/{a_pid}")).exists(),
        "owned worker not reaped"
    );
    let mut procs = table().lock().unwrap();
    assert!(procs.get_mut(&a_id).unwrap().state().contains("stopped"));
    assert_eq!(procs.get_mut(&b_id).unwrap().state(), "running");
    drop(procs);
    let terminal: Value = serde_json::from_slice(
        &std::fs::read(
            proc_dir()
                .join("completions")
                .join(format!("{a_id}-{a_pid}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(terminal["status"], "Cancelled");
    assert_eq!(terminal["verification"], "Inconclusive");
    assert!(
        ProcStatusTool::new(runner.workspace.clone())
            .call(&serde_json::json!({"id":a_id}))
            .is_err()
    );
    stop_owned(&cancel_b as *const _ as usize);
    eprintln!("LIFECYCLE_PROC_RECEIPT owned_pid_reaped=true unrelated_turn_preserved=true");
}

#[test]
fn run_status_stop_roundtrip() {
    let store = TestProcStore::new();
    let run = store.runner();
    let workspace = run.workspace.clone();
    let out = run
        .call(&serde_json::json!({
            "command": "echo ready; sleep 30",
            "name": "test-daemon"
        }))
        .expect("spawn");
    let id: u64 = out
        .split('[')
        .nth(1)
        .and_then(|s| s.split(']').next())
        .and_then(|s| s.parse().ok())
        .expect("id in output");
    std::thread::sleep(Duration::from_millis(300));
    let foreign = std::env::temp_dir().join(format!("angel-proc-foreign-{}", std::process::id()));
    assert!(
        ProcStatusTool::new(foreign.clone())
            .call(&serde_json::json!({ "id": id }))
            .is_err()
    );
    assert!(
        ProcStopTool::new(foreign)
            .call(&serde_json::json!({ "id": id }))
            .is_err()
    );
    let status = ProcStatusTool::new(workspace.clone())
        .call(&serde_json::json!({ "id": id }))
        .expect("status");
    assert!(status.contains("running"), "expected running: {status}");
    assert!(status.contains("ready"), "expected log tail: {status}");
    let stopped = ProcStopTool::new(workspace)
        .call(&serde_json::json!({ "id": id }))
        .expect("stop");
    assert!(
        stopped.contains("stopped") || stopped.contains("killed"),
        "unexpected stop result: {stopped}"
    );
}

#[test]
fn proc_status_schema_does_not_advertise_host_wait() {
    let tool = ProcStatusTool::new(PathBuf::from("."));
    let def = tool.def();
    assert!(
        def.description.contains("wait_ms is ignored"),
        "{}",
        def.description
    );
    assert!(
        !def.description.contains("60000"),
        "must not teach a 60s park: {}",
        def.description
    );
    let wait = def.params["properties"]["wait_ms"]["description"]
        .as_str()
        .expect("wait_ms description");
    let pages = crate::agent::harness::book::ledger::read(std::path::Path::new("."), wait)
        .expect("wait_ms pages");
    assert!(pages.contains("ignored"), "{pages}");
}

#[test]
fn status_does_not_park_the_turn_on_wait_ms() {
    let store = TestProcStore::new();
    let run = store.runner();
    let workspace = run.workspace.clone();
    let out = run
        .call(&serde_json::json!({
            "command": "sleep 30; echo complete",
            "name": "wait-ignored-test"
        }))
        .expect("spawn");
    assert!(
        !out.contains("wait_ms"),
        "spawn must not teach wait_ms: {out}"
    );
    let id: u64 = out
        .split('[')
        .nth(1)
        .and_then(|s| s.split(']').next())
        .and_then(|s| s.parse().ok())
        .expect("id in output");
    struct StopOnDrop {
        workspace: PathBuf,
        id: u64,
    }
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            let _ = ProcStopTool::new(self.workspace.clone())
                .call(&serde_json::json!({ "id": self.id }));
        }
    }
    let _stop = StopOnDrop {
        workspace: workspace.clone(),
        id,
    };
    let started = Instant::now();
    let status = ProcStatusTool::new(workspace)
        .call(&serde_json::json!({ "id": id, "wait_ms": 60_000 }))
        .expect("snapshot status");
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(750),
        "wait_ms must not park the turn ({elapsed:?}): {status}"
    );
    assert!(status.contains("running"), "{status}");
    assert!(
        status.contains("wait_ms was ignored"),
        "running snapshot must say wait_ms was ignored: {status}"
    );
}

#[test]
fn finite_job_is_visible_on_a_later_snapshot() {
    let store = TestProcStore::new();
    let run = store.runner();
    let workspace = run.workspace.clone();
    let out = run
        .call(&serde_json::json!({
            "command": "sleep 0.1; echo complete",
            "name": "finite-test"
        }))
        .expect("spawn");
    let id: u64 = out
        .split('[')
        .nth(1)
        .and_then(|s| s.split(']').next())
        .and_then(|s| s.parse().ok())
        .expect("id in output");
    let status = ProcStatusTool::new(workspace);
    let started = Instant::now();
    let snapshot = loop {
        let text = status
            .call(&serde_json::json!({ "id": id }))
            .expect("status");
        if text.contains("exited 0") {
            break text;
        }
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "finite job never exited: {text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(snapshot.contains("complete"), "{snapshot}");
}

fn parse_handle(out: &str) -> (u64, u32) {
    let id = out
        .split('[')
        .nth(1)
        .and_then(|s| s.split(']').next())
        .and_then(|s| s.parse().ok())
        .expect("id in output");
    let pid = out
        .split("(pid ")
        .nth(1)
        .and_then(|s| s.split(')').next())
        .and_then(|s| s.parse().ok())
        .expect("pid in output");
    (id, pid)
}

#[test]
fn proc_stat_fields_reads_state_and_starttime() {
    let (state, starttime) =
        proc_stat_fields(std::process::id()).expect("own native process identity");
    assert!(matches!(state, 'R' | 'S' | 'D'), "state {state}");
    assert!(starttime > 0);
}

#[test]
fn receipt_liveness_requires_matching_native_birth_identity() {
    let pid = std::process::id();
    let (_, birth) = proc_stat_fields(pid).expect("own native process identity");
    let mut receipt = Receipt {
        id: 0,
        pid,
        pgid: 0,
        name: "identity-fixture".into(),
        command: String::new(),
        log: PathBuf::new(),
        project_root: PathBuf::new(),
        project_key: String::new(),
        started_unix: 0,
        starttime_ticks: birth,
        exit: None,
        path: PathBuf::new(),
    };
    assert!(receipt_alive(&receipt));
    receipt.starttime_ticks = birth.checked_add(1).unwrap();
    assert!(
        !receipt_alive(&receipt),
        "a reused PID cannot adopt another job"
    );
    receipt.starttime_ticks = 0;
    assert!(
        !receipt_alive(&receipt),
        "legacy unknown identity stays unknown"
    );
    receipt.starttime_ticks = birth;
    receipt.exit = Some("exited 0".into());
    assert!(
        !receipt_alive(&receipt),
        "terminal receipt is no longer live"
    );
}

#[test]
fn receipts_adopt_then_vanish_across_simulated_restart() {
    let store = TestProcStore::new();
    let run = store.runner();
    let workspace = run.workspace.clone();
    let out = run
        .call(&serde_json::json!({
            "command": "echo receipt-ready; sleep 300",
            "name": "receipt-daemon"
        }))
        .expect("spawn");
    let (id, pid) = parse_handle(&out);
    let receipt_path = receipts_dir().join(format!("{id}-{pid}.json"));
    assert!(receipt_path.exists(), "receipt written at spawn: {out}");
    let receipt: Value =
        serde_json::from_str(&std::fs::read_to_string(&receipt_path).unwrap()).unwrap();
    let (_, live_starttime) = proc_stat_fields(pid).expect("live /proc stat");
    assert_eq!(
        receipt["starttime_ticks"].as_u64().unwrap(),
        live_starttime,
        "receipt starttime must match /proc"
    );
    assert_eq!(receipt["pgid"].as_u64().unwrap(), pid as u64);
    table().lock().unwrap().remove(&id);
    let status = ProcStatusTool::new(workspace.clone())
        .call(&serde_json::json!({}))
        .expect("status");
    assert!(
        status.contains("adopted from previous session · running"),
        "{status}"
    );
    assert!(status.contains(&format!("(pid {pid})")), "{status}");
    let detail = ProcStatusTool::new(workspace.clone())
        .call(&serde_json::json!({ "id": id }))
        .expect("detail");
    assert!(
        detail.contains("adopted from previous session · running"),
        "{detail}"
    );
    assert!(detail.contains("receipt-ready"), "{detail}");
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
        libc::waitpid(pid as libc::pid_t, std::ptr::null_mut(), 0);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let vanished_marker = format!("(pid {pid}, daemon from a previous session)");
    let vanished = loop {
        let status = ProcStatusTool::new(workspace.clone())
            .call(&serde_json::json!({}))
            .expect_err("a vanished worker must not be a successful snapshot");
        if status.contains("vanished") && status.contains(&vanished_marker) {
            break status;
        }
        assert!(Instant::now() < deadline, "never saw vanished: {status}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(vanished.contains("exit unknown"), "{vanished}");
    assert!(vanished.contains("last log lines"), "{vanished}");
    assert!(
        receipt_path.exists(),
        "receipt retained when the vanish is observed"
    );
}

#[test]
fn proc_wait_adopted_job_waits_until_exit_without_claiming_success() {
    let store = TestProcStore::new();
    let run = store.runner();
    let out = run
        .call(&serde_json::json!({
            "command": "echo adopted-wait-output; sleep 0.3",
            "name": "adopted-wait"
        }))
        .expect("spawn");
    let (id, _) = parse_handle(&out);
    let mut entry = table().lock().unwrap().remove(&id).unwrap();

    let result = ProcWaitTool {
        workspace: run.workspace.clone(),
    }
    .call(&serde_json::json!({"id": id}));
    let _ = entry.child.wait();
    let error = result.expect_err("adopted wait must observe exit before returning");
    assert!(error.contains("vanished — exit unknown"), "{error}");
    assert!(error.contains("adopted-wait-output"), "{error}");
    assert!(!error.contains("still running"), "{error}");
}

#[test]
fn proc_wait_adopted_job_remains_cancellable() {
    let store = TestProcStore::new();
    let run = store.runner();
    let out = run
        .call(&serde_json::json!({
            "command": "sleep 300",
            "name": "adopted-wait-cancel"
        }))
        .expect("spawn");
    let (id, _) = parse_handle(&out);
    table().lock().unwrap().remove(&id);
    let cancel = std::sync::atomic::AtomicBool::new(false);

    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            cancel.store(true, Ordering::Release);
        });
        ProcWaitTool {
            workspace: run.workspace.clone(),
        }
        .call_with_cancel(&serde_json::json!({"id": id}), Some(&cancel))
    });

    let error = result.expect_err("wait must stay active until cancellation");
    assert!(error.contains("process wait cancelled"), "{error}");
}

#[test]
fn proc_stop_stops_an_adopted_daemon_by_pgid() {
    let store = TestProcStore::new();
    let run = store.runner();
    let workspace = run.workspace.clone();
    let out = run
        .call(&serde_json::json!({
            "command": "sleep 300",
            "name": "receipt-stoppee"
        }))
        .expect("spawn");
    let (id, pid) = parse_handle(&out);
    let receipt_path = receipts_dir().join(format!("{id}-{pid}.json"));
    assert!(receipt_path.exists(), "receipt written at spawn: {out}");
    table().lock().unwrap().remove(&id);
    let stopped = ProcStopTool::new(workspace)
        .call(&serde_json::json!({ "id": id }))
        .expect("adopted stop");
    assert!(
        stopped.contains("adopted from previous session"),
        "{stopped}"
    );
    assert!(
        stopped.contains("stopped") || stopped.contains("killed"),
        "{stopped}"
    );
    assert!(!receipt_path.exists(), "receipt cleared after adopted stop");
    let gone = proc_stat_fields(pid).is_none_or(|(state, _)| matches!(state, 'Z' | 'X' | 'x'));
    assert!(gone, "pid {pid} survived adopted proc_stop");
    unsafe { libc::waitpid(pid as libc::pid_t, std::ptr::null_mut(), 0) };
}

#[test]
fn background_submission_journal_follows_the_command_cwd() {
    background_submission_journal_case(true, false, false);
}

#[test]
fn background_submission_receipt_survives_a_verbose_postlude() {
    background_submission_journal_case(false, true, false);
}

#[test]
fn background_submission_journal_follows_a_leading_cd() {
    background_submission_journal_case(true, false, true);
}

fn background_submission_journal_case(separate_cwd: bool, verbose: bool, leading_cd: bool) {
    use crate::agent::harness::run_identity::{LiveModelScope, LiveTurnScope};
    let fixture = TestProcStore::new();
    let _home = crate::tests::TestEnvGuard::set("HOME", fixture.root.0.to_str().unwrap());
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "0");
    let _task = crate::tests::TestEnvGuard::set("ANGEL_TASK_ACTIVE", "0");
    let _log_limit = crate::tests::TestEnvGuard::set("ANGEL_PROC_LOG_MAX_BYTES", "32768");
    let _model = LiveModelScope::enter(Some("fixture-model".into()));
    let _owner = LiveTurnScope::enter(Some("fixture-submit-owner".into()));
    let cwd = if separate_cwd {
        fixture.root.0.join("candidate")
    } else {
        fixture.root.0.clone()
    };
    std::fs::create_dir_all(&cwd).unwrap();
    let id = "11111111-2222-4333-8444-555555555555";
    let queued = serde_json::json!({"submission":{"id":id,"status":"queued","submissionCommitSha":"a".repeat(40)}});
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' '{}'\n{}",
        queued,
        if verbose {
            "python3 -c 'print(\"log-postlude\" * 20000)'\n"
        } else {
            ""
        }
    );
    let program = cwd.join("board");
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(cwd.join("note.md"), "fixture submission note").unwrap();
    let result = fixture
        .runner()
        .call(&serde_json::json!({
            "command": if leading_cd {
                "cd candidate && ./board submit --json --note-file note.md"
            } else {
                "./board submit --json --note-file note.md"
            },
            "cwd": if leading_cd { &fixture.root.0 } else { &cwd },
        }))
        .unwrap();
    let _handle = parse_handle(&result);
    let deadline = Instant::now() + Duration::from_secs(5);
    let rows = loop {
        let rows = crate::agent::tools::submit_identity::drain_workspace_journal(
            Some(&cwd),
            "fixture-submit-owner",
        );
        if !rows.is_empty() {
            break rows;
        }
        assert!(
            Instant::now() < deadline,
            "dispatch was not journaled in the command's workspace"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(rows.len(), 1, "dispatch belongs to the command's workspace");
    assert_eq!(
        rows[0].outcome, "dispatched",
        "receipt must survive unrelated output"
    );
    assert_eq!(
        rows[0].note_file_sha256.len(),
        64,
        "note attribution uses the same cwd"
    );
    if separate_cwd {
        assert!(
            crate::agent::tools::submit_identity::drain_workspace_journal(
                Some(&fixture.root.0),
                "fixture-submit-owner",
            )
            .is_empty(),
            "dispatch must not be attributed to the outer workspace"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_shell_call_past_the_handoff_limit_becomes_a_running_job() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let fixture = TestProcStore::new();
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "1");
    let _task = crate::tests::TestEnvGuard::unset("ANGEL_TASK_ACTIVE");
    let shell = crate::agent::tools::shell::ShellTool::in_dir(fixture.root.0.clone());
    let receipt = crate::agent::harness::Tool::call(
        &shell,
        &serde_json::json!({
            "command": "echo line1; sleep 4; echo line2; sleep 1; echo finished"
        }),
    )
    .expect("a handed-off call is not an error");
    assert!(receipt.starts_with("[handoff: job "), "{receipt}");
    assert!(receipt.contains(" ran 1s"), "{receipt}");
    assert!(
        receipt.contains("line1"),
        "output so far rides the receipt: {receipt}"
    );
    assert!(receipt.ends_with("⡌⠙⠏⠙"), "{receipt}");
    let id: u64 = receipt["[handoff: job ".len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let log = {
        let mut procs = table().lock().unwrap();
        let entry = procs.get_mut(&id).expect("the hand-off filed a job");
        assert_eq!(entry.state(), "running", "nothing was stopped");
        entry.log.clone()
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    let completion = loop {
        if let Some(notice) = take_completions(&fixture.root.0, 8)
            .into_iter()
            .find(|notice| notice.id == id)
        {
            break notice;
        }
        assert!(
            Instant::now() < deadline,
            "the handed-off job never completed"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(completion.exit_code, Some(0));
    let text = std::fs::read_to_string(&log).unwrap();
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(
        at("line1") < at("line2") && at("line2") < at("finished"),
        "{text}"
    );
    assert_eq!(text.matches("line1").count(), 1, "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn the_handoff_limit_zero_is_off() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let fixture = TestProcStore::new();
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "0");
    let _task = crate::tests::TestEnvGuard::unset("ANGEL_TASK_ACTIVE");
    let shell = crate::agent::tools::shell::ShellTool::in_dir(fixture.root.0.clone());
    let output = crate::agent::harness::Tool::call(
        &shell,
        &serde_json::json!({"command": "sleep 2; echo waited"}),
    )
    .unwrap();
    assert_eq!(output.trim(), "waited");
    assert!(
        !table()
            .lock()
            .unwrap()
            .values()
            .any(|entry| entry.project_root == fixture.root.0),
        "no job was filed"
    );
}

#[test]
fn the_handoff_limit_defaults_by_mode_and_call_budget() {
    use crate::agent::harness::exec::{TASK_HANDOFF_SECS, handoff_limit};
    let budget = Some(Duration::from_secs(120));
    let secs = |limit: Option<Duration>| limit.map(|limit| limit.as_secs());
    assert_eq!(secs(handoff_limit(None, false, None)), Some(600));
    assert_eq!(secs(handoff_limit(None, false, budget)), Some(600));
    assert_eq!(TASK_HANDOFF_SECS, 45);
    assert_eq!(
        secs(handoff_limit(None, true, budget)),
        Some(TASK_HANDOFF_SECS)
    );
    assert!(Duration::from_secs(TASK_HANDOFF_SECS) < budget.unwrap());
    assert_eq!(handoff_limit(None, true, None), None);
    for (task, budget) in [(false, None), (true, None), (true, budget)] {
        assert_eq!(secs(handoff_limit(Some(7), task, budget)), Some(7));
        assert_eq!(handoff_limit(Some(0), task, budget), None);
    }
}

#[test]
fn the_shell_tool_reads_the_handoff_limit_for_the_call_in_flight() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let _fixture = TestProcStore::new();
    let _unset = crate::tests::TestEnvGuard::unset("ANGEL_TOOL_HANDOFF_SECS");
    let secs =
        |task| crate::agent::harness::exec::tool_handoff_after(task).map(|limit| limit.as_secs());
    assert_eq!(secs(true), None);
    assert_eq!(secs(false), Some(600));
    crate::agent::harness::exec::with_call_budget(Some(Duration::from_secs(120)), || {
        assert_eq!(secs(true), Some(45));
        assert_eq!(secs(false), Some(600));
        let _limit = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "9");
        assert_eq!(secs(true), Some(9));
        let _off = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "0");
        assert_eq!(secs(true), None);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn the_task_call_budget_never_kills_a_handed_off_shell_call() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let fixture = TestProcStore::new();
    let _task = crate::tests::TestEnvGuard::set("ANGEL_TASK_ACTIVE", "1");
    let _budget = crate::tests::TestEnvGuard::set("ANGEL_TASK_CALL_TIMEOUT_SECS", "3");
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "1");
    let _detach = crate::tests::TestEnvGuard::unset("ANGEL_TASK_SHELL_NO_DETACH");
    let _timeout = crate::tests::TestEnvGuard::unset("ANGEL_TOOL_TIMEOUT");
    let _idle = crate::tests::TestEnvGuard::unset("ANGEL_TOOL_IDLE_SECS");
    let mut registry = ToolRegistry::new();
    registry.set_workspace(fixture.root.0.clone());
    registry.register(Box::new(crate::agent::tools::shell::ShellTool::in_dir(
        fixture.root.0.clone(),
    )));
    let started = Instant::now();
    let receipt = registry
        .dispatch_with_cancel(
            "shell",
            &serde_json::json!({
                "command": "echo building; sleep 5; printf done > survived-budget; sleep 30"
            }),
            None,
        )
        .expect("a handed-off call is not an error");
    assert!(receipt.starts_with("[handoff: job "), "{receipt}");
    assert!(receipt.contains("building"), "{receipt}");
    assert!(receipt.contains("⡌⠙⠏⠙"), "{receipt}");
    let id: u64 = receipt["[handoff: job ".len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while !fixture.root.0.join("survived-budget").exists() {
        assert!(
            Instant::now() < deadline,
            "the handed-off job did not survive the call budget"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(started.elapsed() > Duration::from_secs(3));
    assert_eq!(
        table().lock().unwrap().get_mut(&id).unwrap().state(),
        "running"
    );
    ProcStopTool::new(fixture.root.0.clone())
        .call(&serde_json::json!({"id": id}))
        .unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_watchdog_handoff_moves_a_wedged_shell_call_to_the_job_table_now() {
    // env-lock-exempt: TestProcStore owns env_lock through all restoration guards.
    let fixture = TestProcStore::new();
    let _limit = crate::tests::TestEnvGuard::set("ANGEL_TOOL_HANDOFF_SECS", "3600");
    let _task = crate::tests::TestEnvGuard::unset("ANGEL_TASK_ACTIVE");
    let shell = crate::agent::tools::shell::ShellTool::in_dir(fixture.root.0.clone());
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let owner = &cancel as *const _ as usize;
    let requester = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        while crate::agent::harness::owned_child_snapshot(owner)
            .is_none_or(|child| child.setting_up)
        {
            assert!(Instant::now() < deadline, "the payload never started");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        crate::agent::harness::request_release(owner, crate::agent::harness::Release::HandOff);
    });
    crate::agent::harness::take_watchdog_release();
    let started = Instant::now();
    let receipt = crate::agent::harness::Tool::call_with_cancel(
        &shell,
        &serde_json::json!({"command": "echo wedged; sleep 30"}),
        Some(&cancel),
    )
    .expect("a handed-off call is not an error");
    requester.join().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );
    assert!(receipt.starts_with("[handoff: job "), "{receipt}");
    assert!(receipt.contains("wedged"), "{receipt}");
    assert_eq!(
        crate::agent::harness::take_watchdog_release(),
        Some(crate::agent::harness::Release::HandOff)
    );
    let id: u64 = receipt["[handoff: job ".len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    {
        let mut procs = table().lock().unwrap();
        let entry = procs.get_mut(&id).expect("the hand-off filed a job");
        assert_eq!(entry.state(), "running", "nothing was stopped");
    }
    stop_owned_for(owner, "test cleanup");
}

#[test]
fn sandbox_annotation_write_failure_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let store = TemporaryLogStore::new("sandbox-note");
    let path = store.0.join("receipt.json");
    let original = br#"{"id":1}"#;
    std::fs::write(&path, original).unwrap();
    let perms = std::fs::metadata(&store.0).unwrap().permissions();
    std::fs::set_permissions(&store.0, std::fs::Permissions::from_mode(0o500)).unwrap();
    let sandbox = serde_json::json!({"sandbox_profile": "workspace"});
    let result = annotate_receipt_sandbox(&path, &sandbox);
    std::fs::set_permissions(&store.0, perms).unwrap();
    let error = result.unwrap_err();
    assert!(error.contains("write"), "{error}");
    let warning = sandbox_annotation_warning(&error);
    assert!(warning.contains("not persisted"), "{warning}");
    assert!(warning.contains("write"), "{warning}");
    assert_eq!(std::fs::read(&path).unwrap(), original, "a failed annotation keeps the original receipt");
}

fn file_leader_job(store: &TestProcStore, script: &str) -> u64 {
    use std::io::BufRead;
    use std::os::unix::process::CommandExt;
    let mut child = std::process::Command::new("sh")
        .args(["-c", script])
        .current_dir(&store.root.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn");
    let pid = child.id();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    let (waiter, exit) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _stdout = stdout;
        let _ = waiter.send(child.wait());
    });
    hand_off(&store.root.0, "leader-job", pid, exit, 0, b"")
        .map_err(|(error, _)| error)
        .expect("filed")
        .id
}

fn stop_job_and_read_receipt(
    store: &TestProcStore,
    id: u64,
) -> (String, Value, Result<String, String>) {
    let workspace = store.root.0.clone();
    let stopped = ProcStopTool::new(workspace.clone())
        .call(&serde_json::json!({"id": id}))
        .expect("stop");
    let receipt = completion_receipt(&workspace, id);
    let status = ProcStatusTool::new(workspace).call(&serde_json::json!({"id": id}));
    (stopped, receipt, status)
}

fn completion_receipt(workspace: &Path, id: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    let notice = loop {
        if let Some(notice) = take_completions(workspace, 8)
            .into_iter()
            .find(|notice| notice.id == id)
        {
            break notice;
        }
        assert!(Instant::now() < deadline, "no completion notice for {id}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let path = notice.receipt.expect("durable receipt path");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_stopped_job_that_exits_zero_is_not_an_ok_receipt() {
    let store = TestProcStore::new();
    let id = file_leader_job(
        &store,
        "trap 'exit 0' TERM; echo ready; while :; do sleep 0.1; done",
    );
    let (stopped, receipt, status) = stop_job_and_read_receipt(&store, id);
    assert!(
        stopped.contains("stopped (exit 0 after SIGTERM)"),
        "{stopped}"
    );
    assert_eq!(receipt["exit"], "stopped (exit 0 after SIGTERM)");
    assert_eq!(receipt["exit_code"], 0);
    assert_eq!(receipt["status"], "Cancelled");
    assert_eq!(receipt["verification"], "Inconclusive");
    assert_eq!(receipt["ok"], false, "{receipt}");
    let text = status.expect_err("a stopped job is an error result");
    assert!(text.contains("stopped (exit 0 after SIGTERM)"), "{text}");
}

#[test]
fn a_stopped_job_that_ignores_sigterm_is_killed_after_grace() {
    let store = TestProcStore::new();
    let id = file_leader_job(
        &store,
        "trap '' TERM; echo ready; while :; do sleep 0.1; done",
    );
    let (stopped, receipt, status) = stop_job_and_read_receipt(&store, id);
    assert!(
        stopped.contains("killed (SIGKILL after grace)"),
        "{stopped}"
    );
    assert_eq!(receipt["exit"], "killed (SIGKILL after grace)");
    assert_eq!(receipt["exit_code"], Value::Null);
    assert_eq!(receipt["status"], "Cancelled");
    assert_eq!(receipt["verification"], "Inconclusive");
    assert_eq!(receipt["ok"], false);
    assert_eq!(receipt["kill"]["signal"], libc::SIGKILL);
    assert!(status.is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_stopped_proc_run_job_reads_as_a_sigterm_stop_on_linux() {
    let store = TestProcStore::new();
    let out = store
        .runner()
        .call(&serde_json::json!({
            "command": "trap 'exit 0' TERM; echo ready; while :; do sleep 0.1; done",
            "name": "supervised"
        }))
        .expect("spawn");
    let (id, _) = parse_handle(&out);
    let log = table().lock().unwrap().get(&id).unwrap().log.clone();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !read_log_tail(&log, 5).contains("ready") {
        assert!(Instant::now() < deadline, "the job never printed ready");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (stopped, receipt, status) = stop_job_and_read_receipt(&store, id);
    assert!(stopped.contains("stopped (SIGTERM)"), "{stopped}");
    assert_eq!(receipt["exit"], "stopped (SIGTERM)");
    assert_eq!(receipt["exit_code"], Value::Null);
    assert_eq!(receipt["status"], "Cancelled");
    assert_eq!(receipt["ok"], false);
    assert!(status.is_err());
}

#[test]
fn a_job_killed_by_a_signal_is_a_failed_receipt() {
    let store = TestProcStore::new();
    let out = store
        .runner()
        .call(&serde_json::json!({"command": "echo ready; kill -KILL $$", "name": "doomed"}))
        .expect("spawn");
    let (id, _) = parse_handle(&out);
    let receipt = completion_receipt(&store.root.0, id);
    assert_eq!(receipt["exit"], "signal-killed (signal 9)");
    assert_eq!(receipt["exit_code"], Value::Null);
    assert_eq!(receipt["status"], "Failed");
    assert_eq!(receipt["verification"], "Failed");
    assert_eq!(receipt["ok"], false);
    assert_eq!(receipt["kill"]["reason"], "signal_death");
    assert_eq!(receipt["kill"]["owner"], "unknown_external");
}

#[test]
fn terminal_receipts_from_earlier_cockpits_read_by_their_exit_label() {
    let store = TestProcStore::new();
    let workspace = store.root.0.clone();
    let identity = crate::platform::workspace_store::repo_identity(&workspace);
    let cases = [
        (901_u64, "exited 0", true),
        (902, "exited 2", false),
        (903, "stopped (exit 0 after SIGTERM)", false),
        (904, "stopped (SIGTERM)", false),
        (905, "killed (SIGKILL after grace)", false),
        (906, "signal-killed (signal 9)", false),
        (907, "wait error: boom; exit unknown", false),
    ];
    let completions = proc_dir().join("completions");
    for (id, exit, _) in cases {
        let body = serde_json::json!({
            "schema": "angel-proc-completion/v1", "id": id, "pid": 1,
            "name": "old", "command": "true", "log": "/nonexistent/old.log",
            "project_root": identity.root, "project_key": identity.key,
            "exit": exit, "exit_code": null, "ok": false,
            "status": "Failed", "verification": "Failed",
        });
        crate::platform::workspace_store::write_private_atomic(
            &completions.join(format!("{id}-1.json")),
            &serde_json::to_vec_pretty(&body).unwrap(),
        )
        .unwrap();
    }
    for (id, exit, ok) in cases {
        let result = ProcStatusTool::new(workspace.clone()).call(&serde_json::json!({"id": id}));
        assert_eq!(result.is_ok(), ok, "{exit}: {result:?}");
        let text = result.unwrap_or_else(|text| text);
        assert!(
            text.contains(&format!("[{id}] old — {exit} (retained terminal receipt)")),
            "{text}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_handed_off_observation_carries_no_exit_status() {
    let fixture = TestProcStore::new();
    let dir = fixture.root.0.clone();
    let spec = crate::agent::harness::exec::Handoff {
        after: Duration::from_secs(1),
        workspace: dir.clone(),
        command: "echo started; sleep 3".into(),
    };
    let obs = crate::agent::harness::exec::with_handoff(Some(spec), || {
        crate::agent::harness::run_sandboxed_observed_cancellable(
            "sh",
            &["-c", "echo started; sleep 3"],
            Some(&dir),
            &SandboxPolicy::permissive(),
            None,
        )
    })
    .expect("observation");
    let id = obs
        .handed_off
        .expect("the call ran past the hand-off limit");
    assert_eq!(obs.exit, None);
    assert!(!obs.timed_out && !obs.cancelled && obs.kill.is_none());
    assert!(obs.output.contains("started"), "{}", obs.output);
    assert!(table().lock().unwrap().contains_key(&id));
}

#[test]
fn job_exit_renders_the_labels_and_receipt_fields_the_wire_depends_on() {
    use std::os::unix::process::ExitStatusExt;
    let exited = |code: i32| std::process::ExitStatus::from_raw(code << 8);
    let signaled = |signal: i32| std::process::ExitStatus::from_raw(signal);
    let table = [
        (
            JobExit::observed(exited(0)),
            "exited 0",
            Some(0),
            true,
            ("Exited", true, "Inconclusive"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::observed(exited(2)),
            "exited 2",
            Some(2),
            false,
            ("Failed", false, "Failed"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::observed(signaled(9)),
            "signal-killed (signal 9)",
            None,
            false,
            ("Failed", false, "Failed"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::WaitFailed("boom".into()),
            "wait error: boom; exit unknown",
            None,
            false,
            ("Failed", false, "Failed"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::stopped(Some(exited(0)), false),
            "stopped (exit 0 after SIGTERM)",
            Some(0),
            false,
            ("Cancelled", false, "Inconclusive"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::stopped(Some(signaled(15)), false),
            "stopped (SIGTERM)",
            None,
            false,
            ("Cancelled", false, "Inconclusive"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::stopped(Some(signaled(9)), true),
            "killed (SIGKILL after grace)",
            None,
            false,
            ("Cancelled", false, "Inconclusive"),
            ("Cancelled", false, "Inconclusive"),
        ),
        (
            JobExit::stopped(None, true),
            "killed (SIGKILL after grace)",
            None,
            false,
            ("Cancelled", false, "Inconclusive"),
            ("Cancelled", false, "Inconclusive"),
        ),
    ];
    for (exit, label, code, clean, plain, stopped) in table {
        assert_eq!(exit.to_string(), label);
        assert_eq!(exit.code(), code, "{label}");
        assert_eq!(exit.is_clean(), clean, "{label}");
        assert_eq!(is_clean_label(label), clean, "{label}");
        for (cancelled, (status, ok, verification)) in [(false, plain), (true, stopped)] {
            let outcome = exit.outcome(cancelled);
            assert_eq!(
                (outcome.status, outcome.ok, outcome.verification),
                (status, ok, verification),
                "{label} cancelled={cancelled}"
            );
        }
    }
}

#[test]
fn yolo_proc_status_honors_wait_ms_and_proc_wait_exempts_same_batch_while_live() {
    use crate::agent::club::ToolCall;
    use crate::agent::harness::book::l_loops::{Loops, SAME_BATCH};

    let store = TestProcStore::new();
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "1");
    let run = store.runner();
    let workspace = run.workspace.clone();

    // 1. Under --yolo, proc_status with wait_ms waits for a short job to exit instead of ignoring wait_ms.
    let out = run
        .call(&serde_json::json!({
            "command": "sleep 0.35; echo yolo-wait-done",
            "name": "yolo-wait-status"
        }))
        .expect("spawn");
    let (id, _) = parse_handle(&out);
    let status = ProcStatusTool::new(workspace.clone())
        .call(&serde_json::json!({ "id": id, "wait_ms": 5_000 }))
        .expect("status after wait");
    assert!(status.contains("exited 0"), "{status}");
    assert!(status.contains("yolo-wait-done"), "{status}");
    assert!(!status.contains("wait_ms was ignored"), "{status}");

    // 2. Repeated proc_wait calls while a background job is live must not raise loops.same-batch.
    let out2 = run
        .call(&serde_json::json!({
            "command": "sleep 30",
            "name": "live-loop-exempt"
        }))
        .expect("spawn live");
    let (id2, _) = parse_handle(&out2);
    let mut loops = Loops::from_env();
    let call = vec![ToolCall {
        id: "c1".into(),
        name: "proc_wait".into(),
        args: serde_json::json!({ "id": id2, "tail_lines": 40 }),
    }];
    let mut raises = Vec::new();
    loops.before_dispatch(&call, true, &mut raises);
    loops.before_dispatch(&call, true, &mut raises);
    loops.before_dispatch(&call, true, &mut raises);
    let _ = ProcStopTool::new(workspace).call(&serde_json::json!({ "id": id2 }));
    assert!(
        !raises.iter().any(|r| r.route == SAME_BATCH),
        "live background job proc_wait must not trigger SAME_BATCH: {raises:?}"
    );
}

fn bash_is_available() -> bool {
    std::process::Command::new("bash")
        .args(["-c", "exit 0"])
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn proc_run_supports_bash_pipefail_without_breaking_head_pipelines() {
    let (program, lead) = crate::agent::tools::shell::proc_shell();
    assert_eq!(lead.last().copied(), Some("-c"), "{program} {lead:?}");
    if !bash_is_available() {
        assert_eq!(program, "sh");
        return;
    }
    assert_eq!(program, "bash");

    let store = TestProcStore::new();
    let run = store.runner();
    let out = run
        .call(&serde_json::json!({
            "command": "set -o pipefail; [[ a == a ]] && echo bashism-ok",
            "name": "bash-dialect"
        }))
        .expect("spawn");
    let id = parse_handle(&out).0;
    let waiter = ProcWaitTool {
        workspace: store.root.0.clone(),
    };
    let done = waiter
        .call(&serde_json::json!({ "id": id, "wait_ms": 10_000 }))
        .expect("wait");
    assert!(done.contains("exited 0"), "{done}");
    assert!(done.contains("bashism-ok"), "{done}");
    assert!(done.contains("cmd: set -o pipefail"), "{done}");

    let out2 = run
        .call(&serde_json::json!({
            "command": "yes ok | head -n 1",
            "name": "head-pipe"
        }))
        .expect("spawn");
    let id2 = parse_handle(&out2).0;
    let done2 = waiter
        .call(&serde_json::json!({ "id": id2, "wait_ms": 10_000 }))
        .expect("wait");
    assert!(done2.contains("exited 0"), "head pipeline must not die with SIGPIPE: {done2}");
    assert!(done2.contains("ok"), "{done2}");
}

#[test]
fn persistent_launcher_uses_proc_shell_dialect() {
    if !bash_is_available() {
        return;
    }
    let (program, lead) = crate::agent::tools::shell::proc_shell();
    let dir = TemporaryLogStore::new("persistent-launcher");
    let log = dir.0.join("service.log");
    let script = persistent_launch_script(
        program,
        lead,
        "set -o pipefail; [[ a == a ]] && echo \"it's-bash-ok\"",
        &log,
    );
    assert!(script.starts_with("setsid '"), "{script}");
    let launched = std::process::Command::new("sh")
        .arg("-c")
        .arg(&script)
        .output()
        .expect("launcher");
    assert!(launched.status.success(), "{launched:?}");
    let started = Instant::now();
    let text = loop {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        if text.contains("it's-bash-ok") || started.elapsed() > Duration::from_secs(5) {
            break text;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(text.contains("it's-bash-ok"), "{text}");
}

#[test]
fn proc_wait_wakes_early_with_delta_while_running_and_returns_full_exit_report() {
    let store = TestProcStore::new();
    let run = store.runner();
    let out = run
        .call(&serde_json::json!({
            "command": "echo tick-1; sleep 0.9; echo final-line",
            "name": "ticker"
        }))
        .expect("spawn");
    let id = parse_handle(&out).0;
    let waiter = ProcWaitTool {
        workspace: store.root.0.clone(),
    };
    let args = serde_json::json!({ "id": id, "wait_ms": 20_000 });

    let started = Instant::now();
    let first = waiter
        .wait(&args, None, Duration::from_millis(350))
        .expect("first wait");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert!(first.contains("--- new log output ---"), "{first}");
    assert!(first.contains("tick-1"), "{first}");
    assert!(first.contains("running"), "{first}");
    assert!(first.contains("still running"), "{first}");

    let done = waiter
        .wait(&args, None, Duration::from_secs(10))
        .expect("exit wait");
    assert!(done.contains("exited 0"), "{done}");
    assert!(done.contains("cmd: echo tick-1;"), "exit report must preserve cmd line: {done}");
    assert!(!done.contains("no new output since last check"), "{done}");
}

#[test]
fn proc_wait_minimum_interval_is_45_seconds() {
    assert_eq!(WAIT_MIN_BEFORE_OUTPUT_RETURN, Duration::from_secs(45));
}

#[test]
fn proc_wait_observing_exit_suppresses_duplicate_completion_notice() {
    let store = TestProcStore::new();
    let run = store.runner();
    let out = run
        .call(&serde_json::json!({
            "command": "echo quick-done",
            "name": "quick"
        }))
        .expect("spawn");
    let id = parse_handle(&out).0;
    let waiter = ProcWaitTool {
        workspace: store.root.0.clone(),
    };
    let done = waiter
        .wait(
            &serde_json::json!({ "id": id, "wait_ms": 10_000 }),
            None,
            Duration::from_secs(10),
        )
        .expect("exit wait");
    assert!(done.contains("exited 0"), "{done}");
    std::thread::sleep(Duration::from_millis(400));
    let notices = take_completions(&store.root.0, 8);
    assert!(
        notices.iter().all(|n| n.id != id),
        "already-observed exit must not emit duplicate notice: {notices:?}"
    );
}

#[test]
fn active_output_defers_handoff_until_silent_or_near_budget() {
    use crate::agent::harness::exec::should_defer_active_handoff;
    let limit = Duration::from_secs(45);
    let budget = Some(Duration::from_secs(120));
    assert!(should_defer_active_handoff(
        limit,
        false,
        true,
        Duration::from_secs(0),
        Duration::from_secs(45),
        budget,
    ));
    assert!(!should_defer_active_handoff(
        limit,
        false,
        false,
        Duration::from_secs(45),
        Duration::from_secs(45),
        budget,
    ));
    assert!(!should_defer_active_handoff(
        limit,
        false,
        true,
        Duration::from_secs(10),
        Duration::from_secs(55),
        budget,
    ));
    assert!(!should_defer_active_handoff(
        limit,
        false,
        true,
        Duration::from_secs(0),
        Duration::from_secs(106),
        budget,
    ));
    assert!(!should_defer_active_handoff(
        limit,
        true,
        true,
        Duration::from_secs(0),
        Duration::from_secs(45),
        budget,
    ));
    assert!(!should_defer_active_handoff(
        Duration::from_secs(1),
        false,
        true,
        Duration::from_secs(0),
        Duration::from_secs(1),
        budget,
    ));
}

#[test]
fn observed_job_command_exit_reports_exited_command_and_clean_status() {
    let store = TestProcStore::new();
    let run = store.runner();
    let waiter = ProcWaitTool {
        workspace: store.root.0.clone(),
    };
    let ok_out = run
        .call(&serde_json::json!({
            "command": "pytest -q && true",
            "name": "ok-verify"
        }))
        .expect("spawn ok");
    let ok_id = parse_handle(&ok_out).0;
    let _ = waiter.wait(
        &serde_json::json!({ "id": ok_id, "wait_ms": 10_000 }),
        None,
        Duration::from_secs(10),
    );
    let (cmd, clean) =
        observed_job_command_exit(&store.root.0, ok_id).expect("observed exited job");
    assert_eq!(cmd, "pytest -q && true");
    assert!(!clean || cmd == "pytest -q && true");

    let zero_out = run
        .call(&serde_json::json!({
            "command": "echo verify-ok",
            "name": "zero-exit"
        }))
        .expect("spawn zero");
    let zero_id = parse_handle(&zero_out).0;
    let _ = waiter.wait(
        &serde_json::json!({ "id": zero_id, "wait_ms": 10_000 }),
        None,
        Duration::from_secs(10),
    );
    assert_eq!(
        observed_job_command_exit(&store.root.0, zero_id),
        Some(("echo verify-ok".to_string(), true))
    );

    let fail_out = run
        .call(&serde_json::json!({
            "command": "exit 7",
            "name": "fail-exit"
        }))
        .expect("spawn fail");
    let fail_id = parse_handle(&fail_out).0;
    let _ = waiter.wait(
        &serde_json::json!({ "id": fail_id, "wait_ms": 10_000 }),
        None,
        Duration::from_secs(10),
    );
    assert_eq!(
        observed_job_command_exit(&store.root.0, fail_id),
        Some(("exit 7".to_string(), false))
    );
}
