use super::*;
use serde_json::json;

fn guard() -> LoopGuard {
    LoopGuard::default()
}

#[test]
fn allows_distinct_calls() {
    let mut g = guard();
    assert!(g.evaluate("shell", &json!({"command": "a"})).is_none());
    assert!(g.evaluate("shell", &json!({"command": "b"})).is_none());
    assert!(g.evaluate("shell", &json!({"command": "c"})).is_none());
}

#[test]
fn vetoes_repeat() {
    let mut g = guard();
    let a = json!({"command": "same"});
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("shell", &a).is_none());
    let msg = g.evaluate("shell", &a).expect("third identical call vetoed");
    assert!(msg.contains("loop-guard[repeat]"));
    assert!(msg.contains("3rd"));
}

#[test]
fn veto_does_not_record() {
    let mut g = guard();
    let a = json!({"command": "same"});
    for _ in 0..2 {
        assert!(g.evaluate("shell", &a).is_none());
    }
    assert!(g.evaluate("shell", &a).is_some());
    // After the veto the history is unchanged, so the next identical call
    // vetoes again rather than being allowed through.
    assert!(g.evaluate("shell", &a).is_some());
}

#[test]
fn vetoes_cycle() {
    let mut g = guard();
    let a = json!({"command": "a"});
    let b = json!({"command": "b"});
    // pattern a,b repeated: third full repetition vetoes.
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("shell", &b).is_none());
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("shell", &b).is_none());
    let msg = g.evaluate("shell", &a).expect("cycle vetoed");
    assert!(msg.contains("loop-guard[cycle]"));
}

#[test]
fn hardcap_vetoes() {
    let mut g = LoopGuard::default();
    // Drive executed to the cap with distinct calls.
    for i in 0..600 {
        assert!(g.evaluate("shell", &json!({"command": format!("c{i}")})).is_none());
    }
    let msg = g.evaluate("shell", &json!({"command": "x"})).expect("hardcap vetoed");
    assert!(msg.contains("loop-guard[hardcap]"));
}

#[test]
fn distinct_tools_do_not_collide() {
    let mut g = guard();
    let a = json!({"command": "same"});
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("read_file", &a).is_none());
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("shell", &a).is_none());
    assert!(g.evaluate("shell", &a).is_some());
}