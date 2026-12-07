//! Truncation marking, tool-call argument repair, prose tool-call recovery,
//! and message JSON encoding.

use super::*;

pub(crate) const TRUNCATED_OUTPUT_ERR: &str = "club output was cut off by finish_reason=length; raise the model output token \
     budget or make the request smaller";

pub(crate) const EMPTY_REPLY_REASONING_ONLY_ERR: &str =
    "club returned an empty reply: the model produced reasoning but no answer";

pub(crate) const STREAM_INTERRUPTED_SUFFIX: &str =
    "\n\n[response interrupted: provider stream ended before completion]";

pub(crate) fn mark_truncated(text: &str, policy: OutputBudgetPolicy) -> String {
    format!("{}\n\n[{}]", text.trim_end(), policy.incomplete_message())
}

pub(crate) fn mark_stream_interrupted(text: &str) -> String {
    format!("{}{STREAM_INTERRUPTED_SUFFIX}", text.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolArgRepairKind {
    FenceStripped,
    Balanced,
    UnwrappedString,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ToolArgsParse {
    Exact {
        value: serde_json::Value,
        digest: String,
        length: usize,
    },
    Repaired {
        value: serde_json::Value,
        kind: ToolArgRepairKind,
        digest: String,
        length: usize,
    },
    Unrecoverable {
        digest: String,
        length: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ToolArgRepairRecord {
    pub(crate) call_id: String,
    pub(crate) kind: String,
    pub(crate) digest: String,
    pub(crate) length: usize,
}

const INVALID_TOOL_ARGS_KEY: &str = "__angel_unrecoverable_tool_args";

fn tool_args_digest(raw: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in raw.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("fnv64:{hash:016x}")
}

fn repair_records() -> &'static std::sync::Mutex<std::collections::VecDeque<ToolArgRepairRecord>> {
    static RECORDS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::VecDeque<ToolArgRepairRecord>>,
    > = std::sync::OnceLock::new();
    RECORDS.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()))
}

pub(crate) fn tool_arg_repair_records() -> Vec<ToolArgRepairRecord> {
    repair_records()
        .lock()
        .map(|records| records.iter().cloned().collect())
        .unwrap_or_default()
}

fn record_tool_args(call_id: &str, parsed: &ToolArgsParse) {
    let (kind, digest, length) = match parsed {
        ToolArgsParse::Exact { .. } => return,
        ToolArgsParse::Repaired {
            kind,
            digest,
            length,
            ..
        } => (format!("{kind:?}"), digest.clone(), *length),
        ToolArgsParse::Unrecoverable { digest, length } => {
            ("Unrecoverable".to_string(), digest.clone(), *length)
        }
    };
    if let Ok(mut records) = repair_records().lock() {
        records.push_back(ToolArgRepairRecord {
            call_id: call_id.to_string(),
            kind,
            digest,
            length,
        });
        while records.len() > 256 {
            records.pop_front();
        }
    }
}

pub(crate) fn parsed_tool_args(call_id: &str, raw: &str) -> serde_json::Value {
    let parsed = repair_tool_args(raw);
    record_tool_args(call_id, &parsed);
    match parsed {
        ToolArgsParse::Exact { value, .. } | ToolArgsParse::Repaired { value, .. } => value,
        ToolArgsParse::Unrecoverable { digest, length } => serde_json::json!({
            INVALID_TOOL_ARGS_KEY: { "digest": digest, "length": length }
        }),
    }
}

pub(crate) fn invalid_tool_args_error(args: &serde_json::Value) -> Option<String> {
    let invalid = args.get(INVALID_TOOL_ARGS_KEY)?;
    Some(format!(
        "unrecoverable tool arguments ({} bytes, {})",
        invalid
            .get("length")
            .and_then(|value| value.as_u64())
            .unwrap_or(0),
        invalid
            .get("digest")
            .and_then(|value| value.as_str())
            .unwrap_or("digest unavailable"),
    ))
}

fn strip_markdown_fence(s: &str) -> &str {
    let trimmed = s.trim();
    let without_open = if let Some(rest) = trimmed.strip_prefix("```") {
        // Strip optional info string (e.g. ```json, ```JSON, ```tool_args) up to newline or JSON start.
        if let Some(nl) = rest.find('\n') {
            let info = rest[..nl].trim();
            if info.is_empty() || info.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                &rest[nl + 1..]
            } else {
                rest
            }
        } else if let Some(after_json) = rest
            .strip_prefix("json")
            .or_else(|| rest.strip_prefix("JSON"))
        {
            after_json
        } else {
            rest
        }
    } else {
        trimmed
    };
    let without_open = without_open.trim();
    without_open
        .strip_suffix("```")
        .unwrap_or(without_open)
        .trim()
}

fn unwrap_encoded_json_object(value: serde_json::Value) -> Option<serde_json::Value> {
    let mut current = value;
    let mut unwrapped = false;
    for _ in 0..2 {
        let serde_json::Value::String(inner) = current else {
            break;
        };
        let inner_trimmed = inner.trim();
        if !(inner_trimmed.starts_with('{') || inner_trimmed.starts_with("```")) {
            return None;
        }
        let s2 = strip_markdown_fence(inner_trimmed);
        let parsed = serde_json::from_str::<serde_json::Value>(s2).or_else(|_| {
            let fixed = close_and_clean(s2);
            serde_json::from_str::<serde_json::Value>(&fixed)
        });
        match parsed {
            Ok(next) => {
                current = next;
                unwrapped = true;
            }
            Err(_) => return None,
        }
    }
    (unwrapped && current.is_object()).then_some(current)
}

pub(crate) fn repair_tool_args(raw: &str) -> ToolArgsParse {
    let s = raw.trim();
    let digest = tool_args_digest(raw);
    let length = raw.len();
    if s.is_empty() {
        return ToolArgsParse::Exact {
            value: serde_json::json!({}),
            digest,
            length,
        };
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
        if let Some(unwrapped) = unwrap_encoded_json_object(v.clone()) {
            return ToolArgsParse::Repaired {
                value: unwrapped,
                kind: ToolArgRepairKind::UnwrappedString,
                digest,
                length,
            };
        }
        return ToolArgsParse::Exact {
            value: v,
            digest,
            length,
        };
    }
    let s2 = strip_markdown_fence(s);
    if s2 != s
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(s2)
    {
        let value = unwrap_encoded_json_object(v.clone()).unwrap_or(v);
        return ToolArgsParse::Repaired {
            value,
            kind: ToolArgRepairKind::FenceStripped,
            digest,
            length,
        };
    }
    let fixed = close_and_clean(s2);
    if fixed != s2
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&fixed)
    {
        let value = unwrap_encoded_json_object(v.clone()).unwrap_or(v);
        return ToolArgsParse::Repaired {
            value,
            kind: ToolArgRepairKind::Balanced,
            digest,
            length,
        };
    }
    ToolArgsParse::Unrecoverable { digest, length }
}

pub(crate) fn close_and_clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut stack: Vec<char> = Vec::new();
    let mut in_str = false;
    let mut esc = false;
    for c in s.chars() {
        if in_str {
            if esc {
                out.push(c);
                esc = false;
            } else if c == '\\' {
                out.push(c);
                esc = true;
            } else if c == '"' {
                out.push(c);
                in_str = false;
            } else if c == '\n' {
                out.push_str("\\n");
            } else if c == '\r' {
                out.push_str("\\r");
            } else if c == '\t' {
                out.push_str("\\t");
            } else if (c as u32) < 0x20 {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            } else {
                out.push(c);
            }
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push(c);
            }
            '{' => {
                stack.push('}');
                out.push(c);
            }
            '[' => {
                stack.push(']');
                out.push(c);
            }
            '}' | ']' => {
                trim_trailing_comma(&mut out);
                if stack.last().copied() == Some(c) {
                    stack.pop();
                    out.push(c);
                } else if stack.contains(&c) {
                    while let Some(close) = stack.pop() {
                        out.push(close);
                        if close == c {
                            break;
                        }
                    }
                }
                // Drop stray unmatched closing delimiters rather than leaving invalid JSON.
            }
            _ => out.push(c),
        }
    }
    if in_str {
        if esc {
            // Avoid escaping our synthesized closing quote when truncated mid-escape.
            out.pop();
        }
        out.push('"');
    }
    trim_trailing_comma(&mut out);
    while let Some(close) = stack.pop() {
        out.push(close);
    }
    out
}

pub(crate) fn trim_trailing_comma(out: &mut String) {
    while out.ends_with(|c: char| c.is_whitespace()) {
        out.pop();
    }
    if out.ends_with(',') {
        out.pop();
    }
}

pub(crate) fn extract_prose_tool_calls(content: &str) -> Vec<ToolCall> {
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find("<tool_call") {
        let after_kw = &rest[start + "<tool_call".len()..];
        let Some((attrs, after_open)) = split_tag_open(after_kw) else {
            rest = after_kw;
            continue;
        };
        let (body, next) = match after_open.find("</tool_call>") {
            Some(end) => (
                &after_open[..end],
                &after_open[end + "</tool_call>".len()..],
            ),
            None => (after_open, ""),
        };
        match tag_attr(attrs, "name") {
            Some(name) if !name.trim().is_empty() => {
                push_named_prose_call(name.trim(), body.trim(), &mut calls)
            }
            _ => push_prose_call(body.trim(), &mut calls),
        }
        rest = next;
        if rest.is_empty() {
            break;
        }
    }
    let mut rest = content;
    while let Some(start) = rest.find("<function=") {
        let after = &rest[start + "<function=".len()..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let raw_name = after[..gt].trim();
        let name: String = raw_name
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let body_start = &after[gt + 1..];
        let (body, next, closed) = match body_start.find("</function>") {
            Some(end) => (
                &body_start[..end],
                &body_start[end + "</function>".len()..],
                true,
            ),
            None => (body_start, "", false),
        };
        if !name.is_empty() {
            let trimmed = body.trim();
            if trimmed.is_empty() && closed {
                calls.push(ToolCall {
                    id: format!("prose_{}", calls.len()),
                    name,
                    args: serde_json::json!({}),
                });
            } else {
                push_named_prose_call(&name, trimmed, &mut calls);
            }
        }
        rest = next;
        if rest.is_empty() {
            break;
        }
    }
    if let Some(idx) = content.find("[TOOL_CALLS]") {
        let after = content[idx + "[TOOL_CALLS]".len()..].trim();
        if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(after)
        {
            for v in &arr {
                push_prose_value(v, &mut calls);
            }
        }
    }
    let mut rest = content;
    while let Some(lt) = rest.find('<') {
        let after_lt = &rest[lt + 1..];
        rest = after_lt;
        let name_len = after_lt
            .chars()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
            .map(char::len_utf8)
            .sum::<usize>();
        if name_len < 2 || !after_lt.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        let name = after_lt[..name_len].to_ascii_lowercase();
        let Some(after_gt) = after_lt[name_len..].strip_prefix('>') else {
            continue;
        };
        let json_start = after_gt.trim_start();
        if !json_start.starts_with('{') {
            continue;
        }
        let mut it =
            serde_json::Deserializer::from_str(json_start).into_iter::<serde_json::Value>();
        match it.next() {
            Some(Ok(v)) if v.is_object() => {
                calls.push(ToolCall {
                    id: format!("prose_{}", calls.len()),
                    name,
                    args: v,
                });
                rest = &json_start[it.byte_offset()..];
            }
            Some(Err(e)) if e.is_eof() => {
                push_named_prose_call(&name, json_start, &mut calls);
                break;
            }
            _ => {}
        }
    }
    if calls.is_empty() {
        calls.extend(extract_bare_invocation_tool_calls(content));
    }
    calls
}

const SCAVENGE_MAX_CANDIDATES: usize = 64;
const SCAVENGE_NAME_KEYS: [&str; 3] = ["name", "tool", "tool_name"];
const SCAVENGE_ARG_KEYS: [&str; 3] = ["arguments", "args", "parameters"];

pub(crate) fn scavenge_stranded_tool_calls(content: &str, offered: &[ToolDef]) -> Vec<ToolCall> {
    if offered.is_empty() {
        return Vec::new();
    }
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut rest = content;
    let mut candidates = 0usize;
    while let Some(open) = rest.find('{') {
        if candidates >= SCAVENGE_MAX_CANDIDATES {
            break;
        }
        candidates += 1;
        let candidate = &rest[open..];
        let mut values =
            serde_json::Deserializer::from_str(candidate).into_iter::<serde_json::Value>();
        match values.next() {
            Some(Ok(value)) => match scavenged_call(&value, offered, calls.len()) {
                Some(call) => {
                    calls.push(call);
                    rest = &candidate[values.byte_offset()..];
                }
                None => rest = &candidate[1..],
            },
            _ => rest = &candidate[1..],
        }
    }
    calls
}

fn scavenged_call(
    value: &serde_json::Value,
    offered: &[ToolDef],
    index: usize,
) -> Option<ToolCall> {
    let object = value.as_object()?;
    let name = SCAVENGE_NAME_KEYS
        .iter()
        .find_map(|key| object.get(*key).and_then(|v| v.as_str()))?
        .trim();
    if !offered.iter().any(|def| def.name == name) {
        return None;
    }
    let args = match SCAVENGE_ARG_KEYS.iter().find_map(|key| object.get(*key))? {
        serde_json::Value::String(raw) => match repair_tool_args(raw) {
            ToolArgsParse::Exact { value, .. } | ToolArgsParse::Repaired { value, .. } => value,
            ToolArgsParse::Unrecoverable { .. } => return None,
        },
        other => other.clone(),
    };
    if !args.is_object() {
        return None;
    }
    Some(ToolCall {
        id: format!("scavenge_{index}"),
        name: name.to_string(),
        args,
    })
}

pub(crate) fn contains_raw_tool_markup(content: &str) -> bool {
    let stripped = strip_code_spans(content);
    let lowered = stripped.to_ascii_lowercase();
    if [
        "<tool_call",
        "<function=",
        "</function>",
        "[tool_calls]",
        "<longcat_tool_call",
        "<longcat_arg_key>",
        "<longcat_arg_value>",
        "<parameter=",
        "｜dsml｜",
        "<｜tool▁call",
    ]
    .iter()
    .any(|m| lowered.contains(m))
    {
        return true;
    }
    let mut rest = stripped.as_str();
    while let Some(lt) = rest.find('<') {
        let after_lt = &rest[lt + 1..];
        rest = after_lt;
        let name_len = after_lt
            .chars()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
            .map(char::len_utf8)
            .sum::<usize>();
        if name_len < 2 || !after_lt.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        if after_lt[name_len..]
            .strip_prefix('>')
            .is_some_and(|t| t.trim_start().starts_with('{'))
        {
            return true;
        }
    }
    false
}

pub(crate) fn strip_code_spans(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for (i, seg) in content.split("```").enumerate() {
        if i % 2 != 0 {
            continue;
        }
        for (j, span) in seg.split('`').enumerate() {
            if j % 2 == 0 {
                out.push_str(span);
            }
        }
    }
    out
}

pub(crate) fn push_prose_call(body: &str, calls: &mut Vec<ToolCall>) {
    if push_named_xml_tool_call(body, calls) {
        return;
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        push_prose_value(&v, calls);
    } else {
        let fixed = close_and_clean(body);
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&fixed) {
            push_prose_value(&v, calls);
        }
    }
}

pub(crate) fn push_named_xml_tool_call(body: &str, calls: &mut Vec<ToolCall>) -> bool {
    let Some(name) = xml_tag_text(body, "name") else {
        return false;
    };
    let Some(args) = xml_tag_text(body, "args").or_else(|| xml_tag_text(body, "arguments")) else {
        return false;
    };
    let name = name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return false;
    }
    push_named_prose_call(name, args.trim(), calls);
    true
}

pub(crate) fn xml_tag_text<'a>(body: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let tail = &body[start..];
    let end = tail.find(&close)?;
    Some(&tail[..end])
}

pub(crate) fn split_tag_open(after_kw: &str) -> Option<(&str, &str)> {
    match after_kw.chars().next() {
        Some('>') => Some(("", &after_kw[1..])),
        Some(c) if c.is_whitespace() => {
            let gt = after_kw.find('>')?;
            Some((&after_kw[..gt], &after_kw[gt + 1..]))
        }
        _ => None,
    }
}

pub(crate) fn tag_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = attrs;
    while let Some(pos) = rest.find(key) {
        let at_boundary = rest[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace());
        let after = &rest[pos + key.len()..];
        if at_boundary && let Some(v) = after.trim_start().strip_prefix('=') {
            let v = v.trim_start();
            for q in ['"', '\''] {
                if let Some(inner) = v.strip_prefix(q) {
                    return inner.find(q).map(|end| &inner[..end]);
                }
            }
            return None;
        }
        rest = after;
    }
    None
}

fn xml_param_always_string(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "content"
            | "old"
            | "new"
            | "old_string"
            | "new_string"
            | "path"
            | "file"
            | "file_path"
            | "command"
            | "cmd"
            | "pattern"
            | "query"
            | "glob"
            | "text"
            | "code"
            | "patch"
            | "diff"
            | "message"
            | "prompt"
            | "url"
            | "name"
    )
}

fn strip_xml_param_wrapper_newlines(raw: &str) -> &str {
    let s = raw
        .strip_prefix("\r\n")
        .or_else(|| raw.strip_prefix('\n'))
        .unwrap_or(raw);
    s.strip_suffix("\r\n")
        .or_else(|| s.strip_suffix('\n'))
        .unwrap_or(s)
}

fn extract_xml_parameter_object(body: &str) -> Option<serde_json::Value> {
    if !body.contains("<parameter=") {
        return None;
    }
    let mut map = serde_json::Map::new();
    let mut rest = body;
    while let Some(start) = rest.find("<parameter=") {
        let after = &rest[start + "<parameter=".len()..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let key = after[..gt]
            .trim()
            .trim_matches(['"', '\''])
            .trim();
        let val_start = &after[gt + 1..];
        let (raw_val, next) = match val_start.find("</parameter>") {
            Some(end) => (&val_start[..end], &val_start[end + "</parameter>".len()..]),
            None => (val_start, ""),
        };
        if !key.is_empty() {
            let trimmed = raw_val.trim();
            let preserved = strip_xml_param_wrapper_newlines(raw_val);
            let parsed = if !xml_param_always_string(key)
                && ((trimmed.starts_with('{') && trimmed.ends_with('}'))
                    || (trimmed.starts_with('[') && trimmed.ends_with(']'))
                    || matches!(trimmed, "true" | "false" | "null")
                    || trimmed.parse::<i64>().is_ok()
                    || trimmed.parse::<f64>().is_ok_and(|n| n.is_finite()))
            {
                serde_json::from_str::<serde_json::Value>(trimmed)
                    .unwrap_or_else(|_| serde_json::Value::String(preserved.to_string()))
            } else {
                // Preserve interior newlines and exact leading/trailing indentation
                // for code/text parameters, stripping at most one wrapper newline.
                serde_json::Value::String(preserved.to_string())
            };
            map.insert(key.to_string(), parsed);
        }
        rest = next;
        if rest.is_empty() {
            break;
        }
    }
    (!map.is_empty()).then_some(serde_json::Value::Object(map))
}

pub(crate) fn push_named_prose_call(name: &str, body: &str, calls: &mut Vec<ToolCall>) {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(args) = extract_xml_parameter_object(body) {
        calls.push(ToolCall {
            id: format!("prose_{}", calls.len()),
            name: name.to_string(),
            args,
        });
        return;
    }
    let id = format!("prose_{}", calls.len());
    let args = parsed_tool_args(&id, trimmed);
    if args.is_object() {
        calls.push(ToolCall {
            id,
            name: name.to_string(),
            args,
        });
    }
}

pub(crate) fn extract_bare_invocation_tool_calls(content: &str) -> Vec<ToolCall> {
    let mut rest = content.trim();
    let mut parsed: Vec<ToolCall> = Vec::new();
    while !rest.is_empty() {
        let name_len = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .map(char::len_utf8)
            .sum::<usize>();
        if name_len == 0 {
            return Vec::new();
        }
        let name = &rest[..name_len];
        let after_name = rest[name_len..].trim_start();
        let Some(after_open) = after_name.strip_prefix('(') else {
            return Vec::new();
        };
        let Some((args_src, after_close)) = split_balanced_call_args(after_open) else {
            return Vec::new();
        };
        let Some(args) = bare_invocation_args(name, args_src.trim()) else {
            return Vec::new();
        };
        parsed.push(ToolCall {
            id: format!("prose_{}", parsed.len()),
            name: name.to_string(),
            args,
        });
        rest = after_close.trim_start();
    }
    parsed
}

pub(crate) fn split_balanced_call_args(s: &str) -> Option<(&str, &str)> {
    let mut in_str = false;
    let mut esc = false;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;
    for (idx, c) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.checked_sub(1)?,
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.checked_sub(1)?,
            ')' if brace_depth == 0 && bracket_depth == 0 => {
                return Some((&s[..idx], &s[idx + c.len_utf8()..]));
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn bare_invocation_args(name: &str, args_src: &str) -> Option<serde_json::Value> {
    if args_src.starts_with('{') {
        let fixed = close_and_clean(args_src);
        return serde_json::from_str::<serde_json::Value>(args_src)
            .or_else(|_| serde_json::from_str::<serde_json::Value>(&fixed))
            .ok()
            .filter(|v| v.is_object());
    }
    if name == "delegate" {
        let arr = serde_json::from_str::<serde_json::Value>(&format!("[{args_src}]")).ok()?;
        let arr = arr.as_array()?;
        let club = arr.first()?.as_str()?;
        let task = arr.get(1)?.as_str()?;
        return Some(serde_json::json!({ "club": club, "task": task }));
    }
    None
}

pub(crate) fn push_prose_value(v: &serde_json::Value, calls: &mut Vec<ToolCall>) {
    let Some(name) = v
        .get("name")
        .and_then(|n| n.as_str())
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let id = format!("prose_{}", calls.len());
    let args = match v.get("arguments") {
        Some(serde_json::Value::String(s)) => parsed_tool_args(&id, s),
        Some(obj) if obj.is_object() => obj.clone(),
        None => serde_json::json!({}),
        _ => parsed_tool_args(&id, "unrecoverable non-object arguments"),
    };
    calls.push(ToolCall {
        id,
        name: name.to_string(),
        args,
    });
}

pub(crate) fn messages_to_json(messages: &[ChatMsg], images_ok: bool) -> Vec<serde_json::Value> {
    use serde_json::json;
    let mut out = Vec::with_capacity(messages.len());
    for m in messages {
        out.push(match m.role {
            ChatRole::System => json!({ "role": "system", "content": m.content }),
            ChatRole::User | ChatRole::Harness => {
                if m.attachments.is_empty() {
                    json!({ "role": "user", "content": m.content })
                } else {
                    let mut parts = Vec::with_capacity(1 + m.attachments.len());
                    parts.push(json!({ "type": "text", "text": m.content }));
                    parts.extend(
                        m.attachments
                            .iter()
                            .filter(|a| images_ok || !matches!(a, Media::Image { .. }))
                            .map(Media::to_part),
                    );
                    json!({ "role": "user", "content": parts })
                }
            }
            ChatRole::Tool => {
                let media_parts: Vec<_> = m
                    .attachments
                    .iter()
                    .filter(|a| images_ok || !matches!(a, Media::Image { .. }))
                    .map(Media::to_part)
                    .collect();
                if media_parts.is_empty() {
                    json!({
                        "role": "tool",
                        "tool_call_id": m.tool_call_id,
                        "content": m.content,
                    })
                } else {
                    let mut parts = Vec::with_capacity(1 + media_parts.len());
                    parts.push(json!({ "type": "text", "text": m.content }));
                    parts.extend(media_parts);
                    json!({
                        "role": "tool",
                        "tool_call_id": m.tool_call_id,
                        "content": parts,
                    })
                }
            }
            ChatRole::Assistant => {
                if m.tool_calls.is_empty() {
                    json!({ "role": "assistant", "content": m.content })
                } else {
                    let mut calls = Vec::with_capacity(m.tool_calls.len());
                    for c in m.tool_calls.iter() {
                        let arguments = match &c.args {
                            serde_json::Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        calls.push(json!({
                            "id": c.id,
                            "type": "function",
                            "function": { "name": c.name, "arguments": arguments },
                        }));
                    }
                    json!({ "role": "assistant", "content": m.content, "tool_calls": calls })
                }
            }
        });
    }
    out
}

/// For strict OpenAI Chat Completions endpoints that reject `image_url` parts
/// inside `"role": "tool"` messages, convert tool messages back to plain text
/// and emit a companion `"role": "user"` message carrying the tool images
/// immediately after each contiguous block of tool results.
pub(crate) fn lift_tool_images_to_user(outbound: &mut Vec<serde_json::Value>) {
    use serde_json::json;
    let has_tool_images = outbound.iter().any(|message| {
        message.get("role").and_then(|r| r.as_str()) == Some("tool")
            && message
                .get("content")
                .and_then(|c| c.as_array())
                .is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|p| p.get("type").and_then(|t| t.as_str()) == Some("image_url"))
                })
    });
    if !has_tool_images {
        return;
    }
    let mut rewritten = Vec::with_capacity(outbound.len() + 2);
    let mut pending_media: Vec<serde_json::Value> = Vec::new();
    let flush_media =
        |out: &mut Vec<serde_json::Value>, media: &mut Vec<serde_json::Value>| {
            if media.is_empty() {
                return;
            }
            let count = media.len();
            let mut parts = Vec::with_capacity(1 + count);
            parts.push(json!({
                "type": "text",
                "text": format!("[tool image attachment(s): {count}]"),
            }));
            parts.append(media);
            out.push(json!({
                "role": "user",
                "content": parts,
            }));
        };
    for mut message in std::mem::take(outbound) {
        let is_tool = message.get("role").and_then(|r| r.as_str()) == Some("tool");
        if !is_tool {
            flush_media(&mut rewritten, &mut pending_media);
            rewritten.push(message);
            continue;
        }
        if let Some(parts) = message.get("content").and_then(|c| c.as_array()).cloned() {
            let mut texts = Vec::new();
            let mut lifted = false;
            for part in parts {
                if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                    if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                        texts.push(text.to_string());
                    }
                } else {
                    pending_media.push(part);
                    lifted = true;
                }
            }
            if lifted {
                message["content"] = json!(texts.join("\n"));
            }
        }
        rewritten.push(message);
    }
    flush_media(&mut rewritten, &mut pending_media);
    *outbound = rewritten;
}
