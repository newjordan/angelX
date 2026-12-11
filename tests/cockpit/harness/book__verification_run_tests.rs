use super::*;
use serde_json::json;

fn shell(command: &str) -> ToolCall {
    ToolCall {
        id: String::new(),
        name: "shell".into(),
        args: json!({ "command": command }),
    }
}

fn edited(paths: &[&str]) -> Untested {
    let mut untested = Untested::default();
    untested.note_edit_paths(&paths.iter().map(|p| p.to_string()).collect::<Vec<_>>());
    untested
}

fn owed(untested: &Untested) -> bool {
    untested.fact(None, None, None).is_some()
}

#[test]
fn a_direct_run_of_an_edited_script_or_binary_counts() {
    let mut untested = edited(&["/app/solve.py"]);
    assert!(owed(&untested));
    assert!(untested.note_deliverable_run(&shell("cd /app && python3 solve.py"), true, || None));
    assert!(!owed(&untested));

    let mut untested = edited(&["/app/solve.c"]);
    assert!(untested.note_deliverable_run(
        &shell("gcc -O2 solve.c -o solve && ./solve < in.txt"),
        true,
        || None
    ));
    assert!(!owed(&untested));

    let mut untested = edited(&["/app/solve.c"]);
    assert!(untested.note_deliverable_run(&shell("/app/solve --self-check"), true, || None));
    assert!(!owed(&untested));
}

#[test]
fn compile_only_linters_formatters_and_readers_never_count_as_running() {
    for (edit, command) in [
        ("/app/solve.py", "cat /app/solve.py"),
        ("/app/solve.py", "cd /app && ls -la && head -20 solve.py"),
        ("/app/solve.py", "grep -n main solve.py | head"),
        ("/app/solve.py", "chmod +x solve.py"),
        ("/app/solve.py", "python3 -m py_compile solve.py"),
        ("/app/solve.py", "bash -n solve.py"),
        ("/app/solve.py", "black solve.py"),
        ("/app/solve.py", "ruff check solve.py"),
        ("/app/solve.py", "flake8 solve.py"),
        ("/app/solve.py", "pylint solve.py"),
        ("/app/solve.py", "mypy solve.py"),
        ("/app/solve.py", "pyright solve.py"),
        ("/app/solve.py", "python3 other.py"),
        ("/app/solve.py", "git diff -- solve.py"),
        ("/app/solve.rs", "rustfmt src/solve.rs"),
        ("/app/solve.rs", "cargo fmt --check"),
        ("/app/solve.rs", "rustc --emit=metadata solve.rs"),
        ("/app/solve.c", "gcc -c solve.c"),
        ("/app/solve.c", "gcc -O2 solve.c -o solve"),
        ("/app/solve.c", "clang-format -i solve.c"),
        ("/app/solve.js", "eslint solve.js"),
        ("/app/solve.js", "prettier --write solve.js"),
        ("/app/solve.ts", "tsc --noEmit solve.ts"),
    ] {
        let mut untested = edited(&[edit]);
        assert!(
            !untested.note_deliverable_run(&shell(command), true, || None),
            "must not count as deliverable run: {command}"
        );
        assert!(owed(&untested), "{command}");
    }
}

#[test]
fn inline_interpreter_invocation_and_entry_points_count() {
    for command in [
        "python3 solve.py",
        "python3 /app/solve.py > out.txt 2>&1",
        "time timeout 30 python3 -B solve.py < in.txt",
        "PYTHONPATH=/app python3 -c 'from solve import main; main()'",
        "python3 -m solve",
        "chmod +x solve.py && ./solve.py",
    ] {
        let mut untested = edited(&["/app/solve.py"]);
        assert!(
            untested.note_deliverable_run(&shell(command), true, || None),
            "should count: {command}"
        );
        assert!(!owed(&untested), "{command}");
    }
    for command in ["cargo run --release", "cd /app && go run .", "npm start"] {
        let mut untested = edited(&["/app/src/main.rs"]);
        assert!(untested.note_deliverable_run(&shell(command), true, || None));
        assert!(!owed(&untested));
    }
}

#[test]
fn failed_run_and_later_edit_stay_untested() {
    let mut untested = edited(&["/app/solve.py"]);
    assert!(
        !untested.note_deliverable_run(&shell("python3 solve.py"), false, || {
            panic!("failed run must not fingerprint workspace")
        })
    );
    assert!(owed(&untested));
    assert!(untested.note_deliverable_run(&shell("python3 solve.py"), true, || Some(2)));
    assert!(untested.fact(Some(1), Some(2), None).is_none());
    assert!(untested.fact(Some(1), Some(3), None).is_some());
    untested.note_edit_paths(&["/app/solve.py".to_string()]);
    assert!(owed(&untested));
}

#[test]
fn explicit_make_testsuite_and_verify_scripts_clear_untested_while_plain_make_does_not() {
    for command in [
        "cd /app/ocaml && make -C testsuite one DIR=tests/basic > /tmp/t.log 2>&1; rc=$?; tail -35 /tmp/t.log; test \"$rc\" -eq 0",
        "make --directory=tests run",
        "make check",
        "python /tmp/yelp-ft/verify.py",
        "cd /app && ls -l model.bin && python3 /tmp/verify_output.py",
        "bash /tmp/test_end_to_end.sh",
    ] {
        let mut untested = Untested::default();
        assert!(
            untested.note_deliverable_run(&shell(command), true, || Some(2)),
            "should count: {command}"
        );
        assert!(untested.fact(Some(1), Some(2), None).is_none(), "{command}");
    }
    for command in [
        "make -j4 world.opt",
        "make -C src all",
        "python3 -m py_compile /tmp/verify.py",
        "cat /tmp/verify.py",
        "python3 /tmp/train.py",
    ] {
        let mut untested = edited(&["/app/other.c"]);
        assert!(
            !untested.note_deliverable_run(&shell(command), true, || Some(2)),
            "must NOT count: {command}"
        );
    }
}
