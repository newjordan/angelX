//! ⠧ v — what the tests and checks say about the code.
//!
//! Every fact here is a measurement: the model's own test runs, the pinned
//! acceptance command, the post-write check, a confirming re-run of the last
//! green, the task's own test files and editable paths. None of them vetoes
//! anything. At a tool result a fact is a route on the warpath tail; at the
//! model's answer it is a stop fact for the checkpoint (`q_stop.rs`).

use super::{Primary, Raise, Route, Sub};

const CATALOG: &str = include_str!("../../../../book/v_verification.book");
use crate::agent::harness::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) const CELL: char = '⠧';
pub(crate) const RED: Route = Route::new(CELL, '⠁');
pub(crate) const ACCEPTANCE: Route = Route::new(CELL, '⠃');
pub(crate) const POST_WRITE: Route = Route::new(CELL, '⠉');
pub(crate) const RED_STREAK: Route = Route::new(CELL, '⠙');
pub(crate) const FLAKY: Route = Route::new(CELL, '⠑');
pub(crate) const UNTESTED: Route = Route::new(CELL, '⠋');
pub(crate) const TESTS_EDITED: Route = Route::new(CELL, '⠛');
pub(crate) const OUT_OF_SCOPE: Route = Route::new(CELL, '⠓');
pub(crate) const POSTURE: Route = Route::new(CELL, '⠊');
pub(crate) const POSTURE_COMPACT: Route = Route::new(CELL, '⠚');

pub(crate) const PRIMARY: Primary = Primary {
    cell: CELL,
    name: "verification",
    surface: "what the tests and checks say about the code",
    subs: &[
        Sub {
            route: RED,
            name: "red",
            signal: "the last test run on this exact code failed (run below)",
            action: "",
            ideas: "- The answer is yours either way; if something still fails, say what.",
            pages: &super::catalog_pages::<3>(CATALOG, b'1'),
        },
        Sub {
            route: ACCEPTANCE,
            name: "acceptance",
            signal: "the task's pinned acceptance command is red (receipt below)",
            action: "",
            ideas: "",
            pages: &super::catalog_pages::<4>(CATALOG, b'2'),
        },
        Sub {
            pages: &[],
            route: POST_WRITE,
            name: "post-write",
            signal: "the project check after this edit failed (diagnostics below)",
            action: "fix the first diagnostic before the next edit",
            ideas: "- A check that compiles is not a check that the behavior holds.",
        },
        Sub {
            route: RED_STREAK,
            name: "red-streak",
            signal: "three test runs in a row failed",
            action: "",
            ideas: "- Separate an implementation defect from a missing prerequisite or a broken \
                    test environment.",
            pages: &super::catalog_pages::<5>(CATALOG, b'4'),
        },
        Sub {
            route: FLAKY,
            name: "flaky",
            signal: "a passing run did not hold when re-run on the same code (failing run below)",
            action: "",
            ideas: "- One pass can be luck.",
            pages: &super::catalog_pages::<4>(CATALOG, b'5'),
        },
        Sub {
            route: UNTESTED,
            name: "untested",
            signal: "the workspace changed after the last test run",
            action: "",
            ideas: "",
            pages: &super::catalog_pages::<5>(CATALOG, b'6'),
        },
        Sub {
            route: TESTS_EDITED,
            name: "tests-edited",
            signal: "test files that came with the task were changed (paths below)",
            action: "",
            ideas: "- A pass that leans on edited task tests says little about the code.",
            pages: &super::catalog_pages::<5>(CATALOG, b'7'),
        },
        Sub {
            pages: &[],
            route: OUT_OF_SCOPE,
            name: "out-of-scope",
            signal: "an edit landed outside the task's evaluated paths (paths below)",
            action: "move the change into an editable path; the evaluated copy drops this one",
            ideas: "",
        },
        Sub {
            route: POSTURE,
            name: "posture",
            signal: "the verification posture",
            action: "",
            ideas: "",
            pages: &super::catalog_pages::<2>(CATALOG, b'9'),
        },
        Sub {
            route: POSTURE_COMPACT,
            name: "posture-compact",
            signal: "the verification posture, compact core",
            action: "",
            ideas: "",
            pages: &super::catalog_pages::<3>(CATALOG, b'0'),
        },
    ],
};

pub(crate) struct RedRun {
    pub(crate) workspace: Option<u64>,
    pub(crate) label: String,
    pub(crate) tail: String,
}

impl RedRun {
    pub(crate) fn fact(&self) -> Raise {
        Raise::new(RED, format!("Last run, {}:\n{}", self.label, self.tail))
    }
}

#[derive(Default)]
pub(crate) struct RedStreak {
    failures: usize,
}

impl RedStreak {
    pub(crate) fn observe(&mut self, outcome: VerificationOutcome) -> Option<Raise> {
        match outcome {
            VerificationOutcome::Failed => self.failures += 1,
            VerificationOutcome::Passed => self.failures = 0,
            _ => return None,
        }
        (outcome == VerificationOutcome::Failed && self.failures == 3)
            .then(|| Raise::new(RED_STREAK, "3 test runs in a row failed".to_string()))
    }
}

#[derive(Default)]
pub(crate) struct Untested {
    last_attempt: Option<u64>,
    edited_since: bool,
    edited_paths: Vec<String>,
}

impl Untested {
    pub(crate) fn note_edit(&mut self) {
        self.edited_since = true;
    }

    pub(crate) fn note_edit_paths(&mut self, paths: &[String]) {
        self.edited_since = true;
        for path in paths {
            let path = path.trim();
            if !path.is_empty() && !self.edited_paths.iter().any(|known| known == path) {
                self.edited_paths.push(path.to_string());
            }
        }
    }

    pub(crate) fn note_attempt(&mut self, workspace: Option<u64>) {
        self.last_attempt = workspace;
        self.edited_since = false;
        self.edited_paths.clear();
    }

    pub(crate) fn note_deliverable_run(
        &mut self,
        call: &ToolCall,
        succeeded: bool,
        workspace: impl FnOnce() -> Option<u64>,
    ) -> bool {
        if !succeeded {
            return false;
        }
        let ran_explicit = runs_explicit_verification_command(call);
        if !ran_explicit && (!self.edited_since || !runs_edited_file(call, &self.edited_paths)) {
            return false;
        }
        self.note_attempt(workspace());
        true
    }

    pub(crate) fn fact(
        &self,
        initial: Option<u64>,
        current: Option<u64>,
        prose_only: Option<u64>,
    ) -> Option<Raise> {
        let moved = match (initial, current) {
            (Some(initial), Some(current)) => {
                current != initial
                    && self.last_attempt != Some(current)
                    && prose_only != Some(current)
            }
            _ => false,
        };
        (self.edited_since || moved).then(|| Raise::new(UNTESTED, None))
    }
}

pub(crate) fn is_test_attempt(
    registry: &ToolRegistry,
    call: &ToolCall,
    result: &str,
    self_authored_only: bool,
) -> bool {
    !self_authored_only
        && (verification_outcome(call, result).is_some()
            || is_progress_verifier_call(&call.name, &call.args)
            || shell_runs_tests_anywhere(call)
            || registry
                .routed_execution(call, result)
                .is_some_and(|entry| {
                    entry.outcome.verification != VerificationOutcome::NotApplicable
                }))
}

const NON_RUNNING_PROGRAMS: &str = "cat bat less more head tail tac nl wc grep egrep fgrep rg ag \
    ack find fd ls tree stat file du df echo printf pwd cd pushd popd true false : test [ [[ type \
    which whereis command hash diff cmp sha1sum sha256sum sha512sum md5sum cksum b3sum xxd hexdump \
    od strings readlink realpath basename dirname date sleep id whoami uname nproc printenv git \
    sort uniq cut tr awk gawk sed jq chmod chown chgrp mkdir rmdir touch cp mv rm ln tee mktemp \
    export set unset exit return trap shift alias ps pgrep kill pkill \
    rustfmt black ruff flake8 pylint mypy pyright eslint prettier clang-format gofmt shfmt \
    shellcheck hadolint yamllint clippy-driver \
    gcc g++ cc c++ clang clang++ rustc javac tsc make gmake cmake ninja meson bazel scons ld ar";

const COMMAND_PREFIXES: &[&str] = &[
    "time", "nice", "nohup", "exec", "env", "sudo", "stdbuf", "then", "do", "else", "if", "elif",
    "while", "until", "!",
];

const CONTROL_WORDS: &[&str] = &["for", "case", "select", "in", "done", "fi", "esac"];

const CHECK_ONLY_ARGS: &[&str] = &[
    "py_compile",
    "compileall",
    "--check",
    "--syntax-only",
    "-fsyntax-only",
    "--noEmit",
    "-c",
];

pub(crate) fn runs_explicit_verification_command(call: &ToolCall) -> bool {
    if call.name != "shell" {
        return false;
    }
    let Some(command) = crate::agent::tools::shell::shell_command_arg(&call.args) else {
        return false;
    };
    command
        .split([';', '|', '&', '\n'])
        .any(segment_runs_explicit_verification)
}

fn segment_runs_explicit_verification(segment: &str) -> bool {
    let words: Vec<&str> = segment.split_whitespace().collect();
    let Some(at) = program_word(&words) else {
        return false;
    };
    let program = words[at].trim_start_matches(['(', '{', '$']);
    let name = last_path_component(program);
    let args = &words[at + 1..];
    if matches!(name, "make" | "gmake") {
        let mut idx = 0;
        let mut in_test_dir = false;
        let mut has_test_target = false;
        while idx < args.len() {
            let arg = args[idx];
            if matches!(arg, "-C" | "--directory") {
                if let Some(dir) = args.get(idx + 1) {
                    in_test_dir |= dir.split(['/', '\\']).any(|part| {
                        matches!(
                            part.to_ascii_lowercase().as_str(),
                            "test" | "tests" | "testsuite" | "spec" | "specs"
                        )
                    });
                }
                idx += 2;
                continue;
            }
            if let Some(dir) = arg
                .strip_prefix("--directory=")
                .or_else(|| arg.strip_prefix("-C"))
                .filter(|dir| !dir.is_empty())
            {
                in_test_dir |= dir.split(['/', '\\']).any(|part| {
                    matches!(
                        part.to_ascii_lowercase().as_str(),
                        "test" | "tests" | "testsuite" | "spec" | "specs"
                    )
                });
                idx += 1;
                continue;
            }
            if !arg.starts_with('-') && !arg.contains('=') {
                let target = arg.to_ascii_lowercase();
                if matches!(target.as_str(), "test" | "tests" | "check" | "testsuite") {
                    has_test_target = true;
                }
            }
            idx += 1;
        }
        return in_test_dir || has_test_target;
    }
    let is_script_interp = matches!(
        name,
        "python" | "python3" | "sh" | "bash" | "zsh" | "dash" | "node" | "ruby" | "perl" | "Rscript" | "julia"
    );
    if !is_script_interp {
        return false;
    }
    if args.iter().any(|arg| CHECK_ONLY_ARGS.contains(arg))
        || (matches!(name, "sh" | "bash" | "zsh" | "dash") && args.contains(&"-n"))
        || args.contains(&"-e")
    {
        return false;
    }
    for arg in args {
        if arg.starts_with('-') {
            if matches!(*arg, "-c" | "-m") {
                return false;
            }
            continue;
        }
        let clean = arg.trim_matches(|ch| matches!(ch, '"' | '\'' | ')' | ';'));
        let base = last_path_component(clean).to_ascii_lowercase();
        let stem = base.split('.').next().unwrap_or(&base);
        return stem == "verify"
            || stem.starts_with("verify_")
            || stem.starts_with("verify-")
            || stem.ends_with("_verify")
            || stem == "tests"
            || stem.starts_with("test_")
            || stem.ends_with("_test")
            || stem.starts_with("check_");
    }
    false
}

pub(crate) fn runs_edited_file(call: &ToolCall, edited: &[String]) -> bool {
    if call.name != "shell" {
        return false;
    }
    let Some(command) = crate::agent::tools::shell::shell_command_arg(&call.args) else {
        return false;
    };
    command
        .split([';', '|', '&', '\n'])
        .any(|segment| segment_runs_edited_file(segment, edited))
}

fn last_path_component(token: &str) -> &str {
    token.rsplit(['/', '\\']).next().unwrap_or(token)
}

fn is_env_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.chars()
            .next()
            .is_some_and(|ch| ch == '_' || ch.is_ascii_alphabetic())
            && name
                .chars()
                .all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    })
}

fn program_word(words: &[&str]) -> Option<usize> {
    let mut at = 0;
    while at < words.len() {
        let word = words[at].trim_start_matches(['(', '{', '$']);
        if word.is_empty() || COMMAND_PREFIXES.contains(&word) || is_env_assignment(word) {
            at += 1;
        } else if word == "timeout" {
            at += 1;
            while words.get(at).is_some_and(|arg| {
                arg.starts_with(['-', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9'])
            }) {
                at += 1;
            }
        } else {
            return (!CONTROL_WORDS.contains(&word)).then_some(at);
        }
    }
    None
}

fn runs_project_entry_point(name: &str, args: &[&str]) -> bool {
    let subcommand = args.iter().find(|arg| !arg.starts_with('-')).copied();
    match name {
        "cargo" | "go" | "dotnet" | "uv" | "poetry" => subcommand == Some("run"),
        "npm" | "pnpm" | "yarn" | "bun" => matches!(subcommand, Some("run" | "start")),
        _ => false,
    }
}

fn segment_runs_edited_file(segment: &str, edited: &[String]) -> bool {
    let words: Vec<&str> = segment.split_whitespace().collect();
    let Some(at) = program_word(&words) else {
        return false;
    };
    let program = words[at].trim_start_matches(['(', '{', '$']);
    let name = last_path_component(program);
    let args = &words[at + 1..];
    let is_script_interp = matches!(
        name,
        "python" | "python3" | "sh" | "bash" | "zsh" | "dash" | "node" | "ruby" | "perl"
    );
    if NON_RUNNING_PROGRAMS
        .split_whitespace()
        .any(|known| known == name)
        || args.iter().any(|arg| {
            CHECK_ONLY_ARGS.contains(arg) && !(*arg == "-c" && is_script_interp)
        })
        || (matches!(name, "sh" | "bash" | "zsh" | "dash") && args.contains(&"-n"))
    {
        return false;
    }
    if runs_project_entry_point(name, args) {
        return true;
    }
    let files: Vec<&str> = edited
        .iter()
        .map(|path| last_path_component(path))
        .filter(|file| !file.is_empty())
        .collect();
    let stems: Vec<&str> = files
        .iter()
        .filter_map(|file| file.rsplit_once('.'))
        .map(|(stem, _)| stem)
        .filter(|stem| stem.len() >= 2)
        .collect();
    let tokens: Vec<&str> = segment
        .split(|ch: char| ch.is_whitespace() || "\"'`()<>=,:{}[]".contains(ch))
        .filter(|token| !token.is_empty())
        .collect();
    tokens
        .iter()
        .any(|token| files.contains(&last_path_component(token)))
        || (program.contains('/') && stems.contains(&name))
        || tokens.windows(2).any(|pair| {
            matches!(pair[0], "import" | "from" | "require" | "-m")
                && last_path_component(pair[1])
                    .split('.')
                    .any(|part| stems.contains(&part))
        })
}

pub(crate) struct GreenRun {
    pub(crate) call: ToolCall,
    pub(crate) workspace: Option<u64>,
    pub(crate) substitute: bool,
}

pub(crate) fn confirm_green_extra_runs(_competition: bool) -> usize {
    std::env::var("ANGEL_CONFIRM_GREEN_RUNS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map_or(0, |runs| runs.min(5))
}

pub(crate) const CHANCE_CONFIRM_GREEN_RUNS: usize = 2;

pub(crate) fn confirm_green_by_chance(task_active: bool, competition: bool) -> bool {
    task_active && !competition && std::env::var_os("ANGEL_CONFIRM_GREEN_RUNS").is_none()
}

const CHANCE_MARKERS: &[&str] = &[
    "rand(",
    "random_device",
    "mt19937",
    "_distribution<",
    "std::chrono",
    "std::thread",
    "std::async",
    "rand::",
    "thread_rng",
    "SystemTime",
    "Instant::now",
    "thread::spawn",
    "tokio::spawn",
    "import random",
    "from random",
    "random.",
    "uuid",
    "time.time",
    "datetime.now",
    "threading",
    "asyncio",
    "Math.random",
    "crypto.random",
    "Date.now",
    "new Date(",
    "setTimeout",
    "setInterval",
    "math/rand",
    "time.Now",
    "go func",
    "new Random(",
    "ThreadLocalRandom",
    "currentTimeMillis",
];

const CHANCE_SOURCE_GLOBS: &[&str] = &[
    "*.c", "*.cc", "*.cpp", "*.cxx", "*.h", "*.hh", "*.hpp", "*.hxx", "*.rs", "*.py", "*.js",
    "*.mjs", "*.cjs", "*.jsx", "*.ts", "*.tsx", "*.go", "*.java",
];

const CHANCE_SCAN_MAX_BYTES: u64 = 1024 * 1024;

pub(crate) fn edits_depend_on_chance(
    workspace: &Path,
    edited: &std::collections::BTreeSet<String>,
) -> bool {
    let changed = crate::agent::harness::workspace_state::changed_paths_matching(
        workspace,
        CHANCE_SOURCE_GLOBS,
    )
    .unwrap_or_default();
    edited
        .iter()
        .chain(changed.iter())
        .filter(|path| !is_test_path(path))
        .any(|path| {
            let path = Path::new(path);
            let file = if path.is_absolute() {
                path.to_path_buf()
            } else {
                workspace.join(path)
            };
            std::fs::metadata(&file).is_ok_and(|meta| meta.len() <= CHANCE_SCAN_MAX_BYTES)
                && std::fs::read_to_string(file)
                    .is_ok_and(|source| CHANCE_MARKERS.iter().any(|marker| source.contains(marker)))
        })
}

pub(crate) fn confirm_green_run(
    registry: &ToolRegistry,
    call: &ToolCall,
    extra: usize,
    cancel: &AtomicBool,
) -> Result<usize, (usize, String)> {
    let budget = Duration::from_secs(env_usize("ANGEL_CONFIRM_GREEN_SECS", 60) as u64);
    let started = Instant::now();
    let mut runs = 0;
    while runs < extra && started.elapsed() < budget && !cancel.load(Ordering::Relaxed) {
        runs += 1;
        let output = match registry.dispatch_with_cancel(&call.name, &call.args, Some(cancel)) {
            Ok(output) => output,
            Err(error) => format!("tool error: {error}"),
        };
        let executed =
            turn_event_outcome(call, &output, false).execution == ExecutionOutcome::Succeeded;
        if !executed || verification_outcome(call, &output) == Some(VerificationOutcome::Failed) {
            return Err((runs, output));
        }
    }
    Ok(runs)
}

pub(crate) fn test_run_behind_fallback(call: &ToolCall) -> bool {
    if call.name != "shell" {
        return false;
    }
    let command = crate::agent::tools::shell::shell_command_arg(&call.args).unwrap_or("");
    let Some((primary, _)) = command.split_once("||") else {
        return false;
    };
    let primary: String = primary
        .chars()
        .filter(|ch| !matches!(ch, '(' | ')' | '{' | '}'))
        .collect();
    let args = serde_json::json!({"command": primary.trim()});
    let probe = ToolCall {
        id: String::new(),
        name: "shell".into(),
        args: args.clone(),
    };
    is_verification_call(&probe) || is_progress_verifier_call("shell", &args)
}

pub(crate) fn run_label(call: &ToolCall) -> String {
    let detail = match call.name.as_str() {
        "shell" => crate::agent::tools::shell::shell_command_arg(&call.args)
            .unwrap_or("")
            .to_string(),
        "cargo" => call
            .args
            .get("args")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    };
    if detail.is_empty() {
        format!("`{}`", call.name)
    } else {
        format!(
            "`{}: {}`",
            call.name,
            detail.chars().take(120).collect::<String>()
        )
    }
}

pub(crate) fn tail_chars(text: &str, limit: usize) -> String {
    let text = text.trim_end();
    let skip = text.chars().count().saturating_sub(limit);
    text.chars().skip(skip).collect()
}

pub(crate) const RUN_TAIL_CHARS: usize = 1_500;

pub(crate) fn changed_test_files(root: &Path) -> Option<Vec<String>> {
    Some(
        crate::agent::harness::workspace_state::changed_tracked_paths(root)?
            .into_iter()
            .filter(|path| is_test_path(path))
            .collect(),
    )
}

pub(crate) fn tests_edited_fact(root: &Path, changed_at_start: &[String]) -> Option<Raise> {
    let changed = changed_test_files(root)?
        .into_iter()
        .filter(|path| !changed_at_start.contains(path))
        .collect::<Vec<_>>();
    (!changed.is_empty()).then(|| Raise::new(TESTS_EDITED, changed.join("\n")))
}

pub(crate) fn is_test_path(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or(&path)
        .to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or(&name);
    path.split('/').rev().skip(1).any(|dir| {
        matches!(
            dir.to_ascii_lowercase().as_str(),
            "test" | "tests" | "spec" | "specs" | "__tests__"
        )
    }) || name.contains(".test.")
        || name.contains(".spec.")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || stem.ends_with("test") && stem.len() > 4 && name.ends_with(".java")
        || stem.starts_with("test_")
}

pub(crate) fn task_edit_scope(workspace: &Path) -> Option<Vec<String>> {
    if let Ok(raw) = std::env::var("ANGEL_TASK_EDITABLE_PATHS_JSON") {
        let scope: Vec<String> = serde_json::from_str::<Vec<String>>(&raw)
            .ok()?
            .into_iter()
            .map(|path| path.trim().trim_matches('/').to_string())
            .filter(|path| !path.is_empty())
            .collect();
        return (!scope.is_empty()).then_some(scope);
    }
    let text = std::fs::read_to_string(workspace.join("benchmark.json")).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    let mut scope = Vec::new();
    let mut take = |value: &Value| {
        for key in ["editablePaths", "optionalEditablePaths"] {
            if let Some(list) = value.get(key).and_then(Value::as_array) {
                scope.extend(
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(|path| path.trim_matches('/').to_string()),
                );
            }
        }
    };
    take(&manifest);
    if let Some(tracks) = manifest.get("tracks").and_then(Value::as_array) {
        tracks.iter().for_each(&mut take);
    }
    scope.sort();
    scope.dedup();
    (!scope.is_empty()).then_some(scope)
}

pub(crate) fn out_of_scope_fact(
    scope: Option<&[String]>,
    workspace: &Path,
    call: &ToolCall,
    noted: &mut std::collections::HashSet<String>,
) -> Option<Raise> {
    let scope = scope?;
    let mut outside = Vec::new();
    crate::knowledge::cut::for_each_mutation_target_path(&call.name, &call.args, |path| {
        let relative = Path::new(path)
            .strip_prefix(workspace)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| std::path::PathBuf::from(path));
        let relative = relative
            .to_string_lossy()
            .trim_start_matches("./")
            .to_string();
        let inside = scope
            .iter()
            .any(|allowed| relative == *allowed || relative.starts_with(&format!("{allowed}/")));
        if !inside && noted.insert(relative.clone()) {
            outside.push(relative);
        }
        false
    });
    (!outside.is_empty()).then(|| {
        Raise::new(
            OUT_OF_SCOPE,
            format!(
                "Outside the editable paths: {}\nEditable paths: {}",
                outside.join(", "),
                scope.join(", ")
            ),
        )
    })
}

#[derive(Debug)]
pub(crate) struct TaskAcceptResult {
    pub(crate) passed: bool,
    pub(crate) result_class: &'static str,
    pub(crate) summary: String,
    pub(crate) elapsed_ms: u128,
    pub(crate) output_tail: String,
}

impl TaskAcceptResult {
    pub(crate) fn fact(&self) -> Option<Raise> {
        if self.passed {
            return None;
        }
        let route = if self.result_class == "flaky" {
            FLAKY
        } else {
            ACCEPTANCE
        };
        let evidence = if self.output_tail.is_empty() {
            self.summary.clone()
        } else {
            format!(
                "{}\nFailing run output:\n{}",
                self.summary, self.output_tail
            )
        };
        Some(Raise::inline(route, evidence))
    }
}

pub(crate) fn run_task_accept(command: &str, workspace: &Path) -> TaskAcceptResult {
    run_task_accept_with(|| run_task_accept_once(command, workspace))
}

fn run_task_accept_with(mut run_once: impl FnMut() -> TaskAcceptResult) -> TaskAcceptResult {
    let repeats = env_usize("ANGEL_TASK_ACCEPT_REPEATS", 3).clamp(1, 10);
    let repeat_budget = Duration::from_secs(env_usize("ANGEL_TASK_ACCEPT_REPEAT_SECS", 60) as u64);
    let started = Instant::now();
    let mut result = run_once();
    let mut runs = 1;
    while result.passed && runs < repeats && started.elapsed() < repeat_budget {
        let next = run_once();
        runs += 1;
        if !next.passed {
            if next.result_class == "incomplete" {
                return TaskAcceptResult {
                    summary: format!(
                        "task acceptance output is incomplete on run {runs} of {repeats} \
                         after {} completed pass(es): {}",
                        runs - 1,
                        next.summary
                    ),
                    elapsed_ms: started.elapsed().as_millis(),
                    ..next
                };
            }
            return TaskAcceptResult {
                passed: false,
                result_class: "flaky",
                summary: format!(
                    "task acceptance is nondeterministic: it passed {} run(s), then failed on run \
                     {runs} of {repeats} ({}).",
                    runs - 1,
                    next.summary
                ),
                elapsed_ms: started.elapsed().as_millis(),
                output_tail: next.output_tail,
            };
        }
        result = next;
    }
    if result.passed && runs > 1 {
        result.summary = format!("{} ({runs} consecutive runs)", result.summary);
    }
    result.elapsed_ms = started.elapsed().as_millis();
    result
}

fn run_task_accept_once(command: &str, workspace: &Path) -> TaskAcceptResult {
    let started = Instant::now();
    let timeout =
        Duration::from_secs(env_usize("ANGEL_TASK_ACCEPT_TIMEOUT_SECS", 120).clamp(5, 600) as u64);
    let capture =
        crate::agent::harness::exec::sandboxed_workspace_sh(command, workspace, workspace)
            .and_then(|process| {
                crate::agent::harness::exec::output_timed_captured(process, Some(timeout))
            });
    task_accept_result(capture, started)
}

fn task_accept_result(
    capture: Result<crate::agent::harness::exec::TimedCapture, String>,
    started: Instant,
) -> TaskAcceptResult {
    let Ok(capture) = capture else {
        return TaskAcceptResult {
            passed: false,
            result_class: "spawn_error",
            summary: "task acceptance command could not start".to_string(),
            elapsed_ms: started.elapsed().as_millis(),
            output_tail: String::new(),
        };
    };
    let complete = capture.output_complete();
    let timed_out = capture.timed_out;
    let cancelled = capture.cancelled;
    let output = capture.output;
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push('\n');
    combined.push_str(&String::from_utf8_lossy(&output.stderr));
    let result = crate::agent::tools::build::parse_test_result(&combined);
    let libtest = combined.contains("test result:");
    let passed = output.status.success()
        && !timed_out
        && !cancelled
        && complete
        && (!libtest || (result.passed > 0 && result.failed == 0));
    let status = if timed_out {
        "timed out".to_string()
    } else if cancelled {
        "cancelled".to_string()
    } else if !complete {
        "capture incomplete".to_string()
    } else {
        output
            .status
            .code()
            .map(|code| format!("exit {code}"))
            .unwrap_or_else(|| "terminated by signal".to_string())
    };
    TaskAcceptResult {
        passed,
        result_class: if timed_out {
            "timeout"
        } else if cancelled {
            "cancelled"
        } else if !complete {
            "incomplete"
        } else if passed {
            "passed"
        } else {
            "failed"
        },
        summary: if libtest {
            format!(
                "task acceptance {status}: {} passed / {} failed",
                result.passed, result.failed
            )
        } else {
            format!("task acceptance {status}")
        },
        elapsed_ms: started.elapsed().as_millis(),
        output_tail: if passed {
            String::new()
        } else {
            tail_chars(&combined, RUN_TAIL_CHARS)
        },
    }
}

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/book__accept_capture_tests.rs"]
mod capture_tests;

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/book__verification_run_tests.rs"]
mod run_tests;
