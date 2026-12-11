use super::*;
use serde_json::json;

fn reset() {
    TURN_LEDGER.with(|cell| *cell.borrow_mut() = TurnLedger::default());
}

fn hop(n: usize, tool: &str, args: Value, result: &str, exec: &str, errored: bool) -> usize {
    note_tool_outcome(
        n,
        tool,
        &args,
        result,
        exec,
        errored,
        None,
        None,
        None,
        result.len(),
    );
    note_progress_hop(false);
    TURN_LEDGER.with(|cell| cell.borrow().unproductive_streak)
}

fn shell(n: usize, command: &str) -> usize {
    hop(n, "shell", json!({"command": command}), "done", "ok", false)
}

fn last_credit() -> Value {
    progress_ledger_snapshot()["last_credited_progress"].clone()
}

#[test]
fn a_successful_install_resets_streak_once_and_probes_still_stall() {
    let _guard = crate::tests::env_lock();
    reset();
    assert_eq!(shell(1, "ls /app"), 1);
    assert_eq!(shell(2, "which git python3"), 2);
    assert_eq!(shell(3, "apt-get update && apt-get install -y git python3"), 0);
    assert_eq!(
        last_credit(),
        json!({"hop":3,"kind":"system_or_build_state_changed"})
    );
    assert_eq!(shell(4, "apt-get update && apt-get install -y git python3"), 1);
    assert_eq!(shell(5, "grep \"a > b\" file.txt"), 2);
    assert_eq!(
        hop(
            6,
            "shell",
            json!({"command":"apt-get install -y nginx"}),
            "tool error: exit 100",
            "failed",
            true
        ),
        3
    );
    assert_eq!(shell(7, "apt-get install -y nginx"), 0);
    note_progress_hop(true);
    assert_eq!(shell(9, "apt-get install -y nginx"), 0);
}

#[test]
fn a_background_install_is_credited_only_on_clean_exit() {
    let _guard = crate::tests::env_lock();
    reset();
    let running = "[7] install — running, up 2s (pid 41)\ncmd: apt-get install -y nginx\n--- captured log ---\nReading";
    assert_eq!(hop(1, "proc_status", json!({"id":7}), running, "ok", false), 1);
    let done = "[7] install — exited 0, up 40s (pid 41)\ncmd: apt-get install -y nginx\n--- captured log ---\nSetting up";
    assert_eq!(hop(2, "proc_wait", json!({"id":7}), done, "ok", false), 0);
    assert_eq!(
        last_credit(),
        json!({"hop":2,"kind":"system_or_build_state_changed"})
    );
    let inspect = "[3] scan — exited 0, up 4s (pid 9)\ncmd: ls -R /data\n--- captured log ---\n";
    assert_eq!(hop(3, "proc_wait", json!({"id":3}), inspect, "ok", false), 1);
}
