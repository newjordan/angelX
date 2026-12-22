use super::*;
use serde_json::json;

#[test]
fn stages_call_on_second_sight() {
    let mut c = PatternCapture::default();
    let a = json!({"command": "git status"});
    assert!(c.staged().is_empty());
    c.record_call("shell", &a);
    assert!(c.staged().is_empty());
    c.record_call("shell", &a);
    assert_eq!(c.staged().len(), 1);
    assert_eq!(c.staged()[0].kind, "call");
}

#[test]
fn keys_on_whole_command_not_prefix() {
    let mut c = PatternCapture::default();
    c.record_call("shell", &json!({"command": "cd /tmp && ls"}));
    c.record_call("shell", &json!({"command": "cd /home && ls"}));
    // Different whole commands must not collide on a shared prefix.
    assert!(c.staged().is_empty());
}

#[test]
fn stages_edit_and_error() {
    let mut c = PatternCapture::default();
    c.record_edit("src/main.rs");
    c.record_edit("src/main.rs");
    c.record_error("error[E0425]: cannot find value");
    c.record_error("error[E0425]: cannot find value");
    let kinds: Vec<&str> = c.staged().iter().map(|s| s.kind.as_str()).collect();
    assert!(kinds.contains(&"edit"));
    assert!(kinds.contains(&"error"));
}

#[test]
fn error_lines_are_trimmed_and_capped() {
    let mut c = PatternCapture::default();
    let long = "x".repeat(500);
    c.record_error(&format!("  {long}  "));
    c.record_error(&long);
    assert_eq!(c.staged().len(), 1);
    assert_eq!(c.staged()[0].key.chars().count(), ERROR_LINE_MAX);
}

#[test]
fn save_load_roundtrip_and_promote() {
    let dir = std::env::temp_dir().join("angelx-capture-test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("captures.json");
    let mut c = PatternCapture::default();
    c.record_call("shell", &json!({"command": "same"}));
    c.record_call("shell", &json!({"command": "same"}));
    c.save(&path).unwrap();
    let loaded = PatternCapture::load(&path);
    assert_eq!(loaded.staged().len(), 1);
    let key = loaded.staged()[0].key.clone();
    let mut loaded = loaded;
    assert!(loaded.promote(&key));
    assert!(loaded.staged().is_empty());
    let _ = std::fs::remove_file(&path);
}