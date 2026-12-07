//! Parallel/serial tool batch scheduling and path-overlap policy.
//!
//! Extracted from `harness/tests.rs` without behavior change so the monolith can
//! shrink while preserving the full harness test inventory.
//! Shared `tc` helper for batch fixtures lives here.

use super::*;

#[test]
fn parallel_reads_still_parallelize() {
    let b = vec![
        tc("grep", serde_json::json!({"pattern":"x"})),
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("list_dir", serde_json::json!({"path":"."})),
        tc("web_fetch", serde_json::json!({"url":"https://example.com"})),
        tc("self_map", serde_json::json!({})),
    ];
    assert!(batch_parallelizable_with(&b, true));
    assert!(batch_parallelizable_with(&b, false));
}

#[test]
fn dispatch_parallel_segment_runs_concurrently_and_preserves_context_and_errors() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    struct SlowReadTool {
        name: &'static str,
        seen_depth: Arc<AtomicUsize>,
        sleep_ms: u64,
        fail: bool,
    }
    impl Tool for SlowReadTool {
        fn name(&self) -> &str {
            self.name
        }
        fn def(&self) -> ToolDef {
            ToolDef {
                name: self.name.into(),
                description: String::new(),
                params: serde_json::json!({}),
            }
        }
        fn call(&self, _args: &Value) -> Result<String, String> {
            self.seen_depth
                .store(crate::agent::harness::lane::subcall_depth(), Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(self.sleep_ms));
            if self.fail {
                Err(format!("detailed diagnostic {}", "x".repeat(260)))
            } else {
                Ok("ok".into())
            }
        }
    }

    let seen_depth = Arc::new(AtomicUsize::new(0));
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(SlowReadTool {
        name: "read_file",
        seen_depth: Arc::clone(&seen_depth),
        sleep_ms: 60,
        fail: false,
    }));
    registry.register(Box::new(SlowReadTool {
        name: "web_fetch",
        seen_depth: Arc::clone(&seen_depth),
        sleep_ms: 60,
        fail: true,
    }));
    let calls = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("read_file", serde_json::json!({"path":"b.rs"})),
        tc("read_file", serde_json::json!({"path":"c.rs"})),
        tc("web_fetch", serde_json::json!({"url":"https://x.test"})),
    ];
    let (tx, rx) = mpsc::channel();
    let cancel = AtomicBool::new(false);
    let receipts = Mutex::new(vec![None; calls.len()]);
    let _depth_guard = crate::agent::harness::lane::SubcallDepthGuard::inherit(2);

    let started = Instant::now();
    let results = crate::agent::harness::turn::dispatch::dispatch_parallel_segment(
        &registry,
        &Hooks::default(),
        &calls,
        0,
        1,
        false,
        &tx,
        &cancel,
        None,
        &receipts,
    );
    let elapsed = started.elapsed();

    assert_eq!(results.len(), 4);
    assert!(
        elapsed < Duration::from_millis(200),
        "4×60ms parallel reads must beat 240ms serial floor (took {elapsed:?})"
    );
    assert_eq!(
        seen_depth.load(Ordering::SeqCst),
        2,
        "worker threads must inherit parent subcall_depth"
    );
    let events: Vec<TurnEvent> = rx.try_iter().collect();
    let error_summary = events.iter().find_map(|ev| match ev {
        TurnEvent::ToolResult { name, summary, .. } if name == "web_fetch" => Some(summary.clone()),
        _ => None,
    });
    assert!(
        error_summary
            .as_deref()
            .is_some_and(|s| s.starts_with("tool error:") && s.len() > 260),
        "parallel dispatch must preserve full tool error summaries: {error_summary:?}"
    );
}

#[test]
fn disjoint_writes_parallelize_unless_disabled() {
    let b = vec![
        tc(
            "write_file",
            serde_json::json!({"path":"a.rs","content":"1"}),
        ),
        tc("str_replace", serde_json::json!({"path":"b.rs"})),
        tc("multi_edit", serde_json::json!({"path":"dir/c.rs"})),
    ];
    assert!(
        batch_parallelizable_with(&b, true),
        "disjoint writes run together"
    );
    assert!(
        !batch_parallelizable_with(&b, false),
        "disabled → writes serialize"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_parent_aliases_serialize_while_known_disjoint_writes_stay_parallel() {
    use std::os::unix::fs::symlink;

    let root = scratch("footprint_parent_alias");
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    symlink("real", root.join("alias")).unwrap();
    let boundary = WorkspaceBoundary::new(&root);

    let aliases = vec![
        tc(
            "write_file",
            serde_json::json!({"path":"real/x","content":"one"}),
        ),
        tc(
            "str_replace",
            serde_json::json!({"path":"alias/x","old":"one","new":"two"}),
        ),
    ];
    assert!(!batch_parallelizable_in_with(&boundary, &aliases, true));
    assert_eq!(
        batch_segments_in_with(&boundary, &aliases, true),
        vec![0..1, 1..2],
        "two aliases of one confined parent must form only serial segments"
    );

    let disjoint = vec![
        tc(
            "write_file",
            serde_json::json!({"path":"real/a","content":"one"}),
        ),
        tc(
            "write_file",
            serde_json::json!({"path":"other/b","content":"two"}),
        ),
    ];
    assert!(batch_parallelizable_in_with(&boundary, &disjoint, true));
    assert_eq!(
        batch_segments_in_with(&boundary, &disjoint, true),
        vec![0..2]
    );

    let unknown_parent = vec![
        tc("write_file", serde_json::json!({"path":"missing/a"})),
        tc("write_file", serde_json::json!({"path":"other/b"})),
    ];
    assert!(
        !batch_parallelizable_in_with(&boundary, &unknown_parent, true),
        "an unknown ancestor must serialize until confinement resolves it"
    );

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn overlapping_writes_serialize() {
    let b = vec![
        tc("write_file", serde_json::json!({"path":"a.rs"})),
        tc("str_replace", serde_json::json!({"path":"a.rs"})),
    ];
    assert!(!batch_parallelizable_with(&b, true));
}

#[test]
fn absolute_path_batches_fail_closed_to_serial_scheduling() {
    let writes = vec![
        tc("write_file", serde_json::json!({"path":"/workspace/a.rs"})),
        tc("str_replace", serde_json::json!({"path":"b.rs"})),
    ];
    assert!(
        !batch_parallelizable_with(&writes, true),
        "without the registry root, an absolute mutation must stay serial"
    );

    let read_write = vec![
        tc("read_file", serde_json::json!({"path":"/workspace/a.rs"})),
        tc("write_file", serde_json::json!({"path":"b.rs"})),
    ];
    assert!(
        !batch_parallelizable_with(&read_write, true),
        "an absolute read is broad for conflict purposes"
    );
}

#[test]
fn tool_repair_is_classified_mutating_not_parallel_safe() {
    assert!(!is_parallel_safe("tool_repair"));
    assert!(matches!(
        footprint("tool_repair", &serde_json::json!({}), true),
        Footprint::Effect
    ));
    let b = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("tool_repair", serde_json::json!({})),
    ];
    assert!(
        !batch_parallelizable_with(&b, true),
        "tool_repair must not run concurrently with other calls"
    );
}

#[test]
fn writes_to_same_file_via_dot_segments_serialize() {
    let b = vec![
        tc(
            "write_file",
            serde_json::json!({"path":"a/x","content":"1"}),
        ),
        tc(
            "write_file",
            serde_json::json!({"path":"a/./x","content":"2"}),
        ),
    ];
    assert!(
        !batch_parallelizable_with(&b, true),
        "a/x and a/./x are the same file → must serialize"
    );
    let b2 = vec![
        tc(
            "write_file",
            serde_json::json!({"path":"a/x","content":"1"}),
        ),
        tc(
            "str_replace",
            serde_json::json!({"path":"a/b/../x","content":"2"}),
        ),
    ];
    assert!(
        !batch_parallelizable_with(&b2, true),
        "a/x and a/b/../x resolve equal → must serialize"
    );
}

#[test]
fn write_with_broad_read_serializes() {
    let b = vec![
        tc("grep", serde_json::json!({"pattern":"x"})),
        tc("write_file", serde_json::json!({"path":"a.rs"})),
    ];
    assert!(!batch_parallelizable_with(&b, true));
}

#[test]
fn read_file_vs_write_respects_path_overlap() {
    let ok = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("write_file", serde_json::json!({"path":"b.rs"})),
    ];
    assert!(batch_parallelizable_with(&ok, true));
    let bad = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("write_file", serde_json::json!({"path":"./a.rs"})),
    ];
    assert!(
        !batch_parallelizable_with(&bad, true),
        "same file (./ normalized) conflicts"
    );
}

#[test]
fn effectful_calls_force_serial() {
    let shell = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("shell", serde_json::json!({"cmd":"ls"})),
    ];
    assert!(!batch_parallelizable_with(&shell, true));
    let patch = vec![
        tc("write_file", serde_json::json!({"path":"a.rs"})),
        tc("apply_patch", serde_json::json!({"patch":"..."})),
    ];
    assert!(!batch_parallelizable_with(&patch, true));
}

#[test]
fn mixed_batches_segment_parallel_runs_around_effect_barriers() {
    let calls = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc("read_file", serde_json::json!({"path":"b.rs"})),
        tc("shell", serde_json::json!({"cmd":"cargo metadata"})),
        tc("grep", serde_json::json!({"pattern":"App"})),
        tc("read_file", serde_json::json!({"path":"c.rs"})),
    ];
    assert_eq!(batch_segments_with(&calls, true), vec![0..2, 2..3, 3..5]);
}

#[test]
fn mixed_batch_segments_preserve_conflict_order_and_cover_every_call_once() {
    let calls = vec![
        tc("read_file", serde_json::json!({"path":"a.rs"})),
        tc(
            "write_file",
            serde_json::json!({"path":"a.rs","content":"next"}),
        ),
        tc("read_file", serde_json::json!({"path":"b.rs"})),
        tc(
            "write_file",
            serde_json::json!({"path":"c.rs","content":"next"}),
        ),
    ];
    let segments = batch_segments_with(&calls, true);
    assert_eq!(segments, vec![0..1, 1..4]);
    assert_eq!(
        segments.into_iter().flatten().collect::<Vec<_>>(),
        (0..calls.len()).collect::<Vec<_>>()
    );
}

#[test]
fn paths_overlap_is_component_wise() {
    assert!(paths_overlap(Path::new("a/b.rs"), Path::new("a/b.rs")));
    assert!(paths_overlap(Path::new("a"), Path::new("a/b.rs")));
    assert!(!paths_overlap(Path::new("a/b.rs"), Path::new("a/bc.rs")));
    assert!(!paths_overlap(Path::new("a.rs"), Path::new("b.rs")));
}
