use super::*;

#[test]
fn hostile_tool_call_index_does_not_blow_up_allocation() {
    let mut acc = StreamAccumulator::default();
    let chunk = serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [
            { "index": 100_000_000u64, "id": "x", "function": { "name": "f" } }
        ] } }]
    });
    let _ = acc.apply_chunk(&chunk);
    assert!(
        acc.tool_calls.len() <= 1024,
        "index cap must bound tool_calls growth, got {}",
        acc.tool_calls.len()
    );

    let mut acc = StreamAccumulator::default();
    let chunk = serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [
            { "index": 2u64, "id": "y", "function": { "name": "g" } }
        ] } }]
    });
    let _ = acc.apply_chunk(&chunk);
    assert_eq!(acc.tool_calls.len(), 3);
}

#[test]
fn indexless_tool_calls_separate_by_id_and_preserve_arguments() {
    let mut acc = StreamAccumulator::default();
    let chunk1 = serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [
            { "id": "call_a", "function": { "name": "read_file", "arguments": "{\"path\":" } }
        ] } }]
    });
    let chunk2 = serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [
            { "function": { "arguments": "\"a.rs\"}" } }
        ] } }]
    });
    let chunk3 = serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [
            { "id": "call_b", "function": { "name": "grep", "arguments": "{\"pattern\":\"foo\"}" } }
        ] } }]
    });
    let _ = acc.apply_chunk(&chunk1);
    let _ = acc.apply_chunk(&chunk2);
    let _ = acc.apply_chunk(&chunk3);
    assert_eq!(acc.tool_calls.len(), 2);
    assert_eq!(acc.tool_calls[0].id, "call_a");
    assert_eq!(acc.tool_calls[0].name, "read_file");
    assert_eq!(acc.tool_calls[0].args, "{\"path\":\"a.rs\"}");
    assert_eq!(acc.tool_calls[1].id, "call_b");
    assert_eq!(acc.tool_calls[1].name, "grep");
    assert_eq!(acc.tool_calls[1].args, "{\"pattern\":\"foo\"}");
}
