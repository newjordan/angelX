//! Planning / scratchpad tools: `todo` (the agent's own in-registry plan, Claude
//! Code's TodoWrite pattern) and `notes` (a durable project-bound note store).
//! Both keep state behind an `Arc<Mutex>` so it persists across turns within a
//! session.

use crate::agent::club::ToolDef;
use crate::agent::harness::Tool;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(crate) const TODO_STATE_PREFIX: &str = "[todo-state/v1] ";
const TODO_MAX_ITEMS: usize = 64;
const TODO_TEXT_MAX_CHARS: usize = 500;

#[derive(Clone, serde::Serialize)]
pub(crate) struct TodoItem {
    id: usize,
    text: String,
    done: bool,
}

#[derive(Default)]
pub(crate) struct TodoState {
    items: Vec<TodoItem>,
    next_id: usize,
}

pub(crate) struct TodoTool {
    state: Arc<Mutex<TodoState>>,
}
impl TodoTool {
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(TodoState::default())),
        }
    }
}

fn render_todos(state: &TodoState) -> String {
    let machine = serde_json::json!({
        "next_id": state.next_id,
        "items": state.items,
    });
    format!("{TODO_STATE_PREFIX}{machine}")
}

fn todo_text(raw: &str) -> Result<Option<String>, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > TODO_TEXT_MAX_CHARS {
        return Err(format!(
            "todo text exceeds {TODO_TEXT_MAX_CHARS} characters"
        ));
    }
    Ok(Some(text.to_string()))
}

impl Tool for TodoTool {
    fn name(&self) -> &str {
        "todo"
    }
    fn def(&self) -> ToolDef {
        let mut definition = crate::agent::harness::core_catalog::baseline_def("todo");
        *definition.params.pointer_mut("/properties/text/maxLength").expect("embedded tool schema") = serde_json::json!(TODO_TEXT_MAX_CHARS);
        *definition.params.pointer_mut("/properties/items/maxItems").expect("embedded tool schema") = serde_json::json!(TODO_MAX_ITEMS);
        *definition.params.pointer_mut("/properties/items/items/maxLength").expect("embedded tool schema") = serde_json::json!(TODO_TEXT_MAX_CHARS);
        definition
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        let action = args["action"].as_str().unwrap_or("list");
        let mut st = self.state.lock().map_err(|_| "todo state poisoned")?;
        match action {
            "list" => Ok(render_todos(&st)),
            "add" => {
                let text = todo_text(args["text"].as_str().ok_or("missing 'text'")?)?
                    .ok_or("'text' must not be empty")?;
                st.next_id += 1;
                let id = st.next_id;
                st.items.push(TodoItem {
                    id,
                    text,
                    done: false,
                });
                Ok(format!("added #{id}\n{}", render_todos(&st)))
            }
            "complete" => {
                let id = args["id"].as_u64().ok_or("missing 'id'")? as usize;
                let found = st
                    .items
                    .iter_mut()
                    .find(|t| t.id == id)
                    .map(|t| t.done = true)
                    .is_some();
                if found {
                    Ok(format!("completed #{id}\n{}", render_todos(&st)))
                } else {
                    Err(format!("no todo #{id}"))
                }
            }
            "set" => {
                let arr = args["items"].as_array().ok_or("missing 'items' array")?;
                if arr.len() > TODO_MAX_ITEMS {
                    return Err(format!("'items' exceeds {TODO_MAX_ITEMS} entries"));
                }
                let texts = arr
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .ok_or_else(|| "each item must be a string".to_string())
                            .and_then(todo_text)
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                st.items.clear();
                st.next_id = 0;
                for text in texts {
                    st.next_id += 1;
                    let id = st.next_id;
                    st.items.push(TodoItem {
                        id,
                        text,
                        done: false,
                    });
                }
                Ok(format!(
                    "set {} todo(s)\n{}",
                    st.items.len(),
                    render_todos(&st)
                ))
            }
            other => Err(format!(
                "unknown action {other:?}\n{}",
                crate::agent::harness::book::d467_receipts::TODO_ACTIONS.cells()
            )),
        }
    }
}

pub(crate) const HANDOFF_STATE_PREFIX: &str = "[handoff-note/v1]\n";
pub(crate) const HANDOFF_NOTE_MAX_CHARS: usize = 6_000;
pub(crate) const HANDOFF_NOTE_MIN_CHARS: usize = 200;

const HANDOFF_SCHEMA: &str = "angel-handoff/v1";

const HANDOFF_STALE_AFTER_SECS: u64 = 6 * 60 * 60;

fn handoff_age_compact(secs: u64) -> String {
    if secs < 3_600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3_600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

fn stale_handoff_banner(written_unix: u64) -> Option<String> {
    if written_unix == 0 {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let age = now.saturating_sub(written_unix);
    (age >= HANDOFF_STALE_AFTER_SECS).then(|| {
        format!(
            "{} {}\n",
            crate::agent::harness::book::s_sources::HANDOFF_STALE.cells(),
            handoff_age_compact(age)
        )
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HandoffRecord {
    schema: String,
    workspace: PathBuf,
    project_key: String,
    written_unix: u64,
    note: String,
}

fn handoff_path(workspace: &std::path::Path) -> PathBuf {
    if let Some(path) = std::env::var_os("ANGEL_HANDOFF_FILE").filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    let identity = crate::platform::workspace_store::repo_identity(workspace);
    crate::platform::workspace_store::workspace_json_path_in(
        &crate::platform::workspace_store::angel_subdir("handoff"),
        &identity.root,
    )
}

pub(crate) fn load_workspace_handoff(workspace: &std::path::Path) -> Option<String> {
    let (note, written_unix) = HandoffTool::new(workspace).load_disk()?;
    Some(match stale_handoff_banner(written_unix) {
        Some(banner) => format!("{banner}{note}"),
        None => note,
    })
}

/// Second persistence trigger: compaction lands any collected handoff note on
/// disk if it is missing or changed, so continuity does not depend solely on
/// the handoff tool persisting earlier in the session.
pub(crate) fn persist_handoff_snapshot(
    workspace: &std::path::Path,
    note: &str,
) -> Result<bool, String> {
    let trimmed = note.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let tool = HandoffTool::new(workspace);
    if tool
        .load_disk()
        .is_some_and(|(existing, _)| existing.trim() == trimmed)
    {
        return Ok(false);
    }
    tool.persist(trimmed)?;
    Ok(true)
}

pub(crate) struct HandoffTool {
    state: Arc<Mutex<Option<String>>>,
    path: PathBuf,
    workspace: PathBuf,
    project_key: String,
}
impl HandoffTool {
    pub(crate) fn new(workspace: &std::path::Path) -> Self {
        let identity = crate::platform::workspace_store::repo_identity(workspace);
        Self {
            state: Arc::new(Mutex::new(None)),
            path: handoff_path(workspace),
            workspace: identity.root,
            project_key: identity.key,
        }
    }

    fn load_disk(&self) -> Option<(String, u64)> {
        let raw = std::fs::read_to_string(&self.path).ok()?;
        let record = serde_json::from_str::<HandoffRecord>(&raw).ok()?;
        (record.schema == HANDOFF_SCHEMA
            && record.workspace == self.workspace
            && record.project_key == self.project_key
            && !record.note.trim().is_empty())
        .then_some((record.note, record.written_unix))
    }

    fn persist(&self, note: &str) -> Result<(), String> {
        let record = HandoffRecord {
            schema: HANDOFF_SCHEMA.to_string(),
            workspace: self.workspace.clone(),
            project_key: self.project_key.clone(),
            written_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            note: note.to_string(),
        };
        let bytes =
            serde_json::to_vec_pretty(&record).map_err(|e| format!("encode handoff: {e}"))?;
        crate::platform::workspace_store::write_private_atomic(&self.path, &bytes)
            .map_err(|error| format!("persist handoff: {error}"))
    }
}

impl Tool for HandoffTool {
    fn name(&self) -> &str {
        "handoff"
    }
    fn def(&self) -> ToolDef {
        let mut definition = crate::agent::harness::core_catalog::baseline_def("handoff");
        *definition.params.pointer_mut("/properties/note/minLength").expect("embedded tool schema") = serde_json::json!(HANDOFF_NOTE_MIN_CHARS);
        *definition.params.pointer_mut("/properties/note/maxLength").expect("embedded tool schema") = serde_json::json!(HANDOFF_NOTE_MAX_CHARS);
        definition
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        let mut state = self.state.lock().map_err(|_| "handoff state poisoned")?;
        let action = args["action"]
            .as_str()
            .unwrap_or(if args["note"].is_string() {
                "write"
            } else {
                "show"
            });
        match action {
            "show" => {
                if let Some(note) = state.as_ref() {
                    return Ok(format!("{HANDOFF_STATE_PREFIX}{note}"));
                }
                match self.load_disk() {
                    Some((note, written_unix)) => {
                        *state = Some(note.clone());
                        let banner = stale_handoff_banner(written_unix).unwrap_or_default();
                        Ok(format!("{HANDOFF_STATE_PREFIX}{banner}{note}"))
                    }
                    None => Ok(format!(
                        "(no handoff note recorded yet)\n{}",
                        crate::agent::harness::book::d467_receipts::HANDOFF_WRITE.cells()
                    )),
                }
            }
            "write" => {
                let note = args["note"].as_str().ok_or("missing 'note'")?.trim();
                if note.is_empty() {
                    return Err("'note' must not be empty".to_string());
                }
                let chars = note.chars().count();
                if chars < HANDOFF_NOTE_MIN_CHARS {
                    return Err(format!(
                        "handoff note is {chars} chars — below the {HANDOFF_NOTE_MIN_CHARS}-char \
                         floor.\n{}",
                        crate::agent::harness::book::d46_recovery::run(&[
                            crate::agent::harness::book::d467_receipts::BRIEF_NAMES,
                            crate::agent::harness::book::d467_receipts::FULL_BRIEF,
                        ])
                    ));
                }
                if chars > HANDOFF_NOTE_MAX_CHARS {
                    return Err(format!(
                        "handoff note exceeds {HANDOFF_NOTE_MAX_CHARS} characters\n{}",
                        crate::agent::harness::book::d467_receipts::DENSE_BRIEF.cells()
                    ));
                }
                self.persist(note)?;
                *state = Some(note.to_string());
                Ok(format!("{HANDOFF_STATE_PREFIX}{note}"))
            }
            other => Err(format!(
                "unknown action {other:?}\n{}",
                crate::agent::harness::book::d467_receipts::HANDOFF_ACTIONS.cells()
            )),
        }
    }
}

const NOTES_SCHEMA: &str = "angel-project-notes/v1";

/// Ledger entry for a project note: each note carries a deterministic content
/// id, and `action=replace` records which prior id it supersedes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct NoteEntry {
    pub(crate) id: String,
    pub(crate) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) supersedes: Option<String>,
}

fn note_id(text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in text.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NotesRecord {
    schema: String,
    workspace: PathBuf,
    project_key: String,
    notes: Vec<String>,
    #[serde(default)]
    entries: Vec<NoteEntry>,
}

fn notes_path(workspace: &std::path::Path) -> PathBuf {
    if let Some(path) = std::env::var_os("ANGEL_NOTES_FILE").filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    let identity = crate::platform::workspace_store::repo_identity(workspace);
    crate::platform::workspace_store::workspace_json_path_in(
        &crate::platform::workspace_store::angel_subdir("notes"),
        &identity.root,
    )
}

pub(crate) struct NotesTool {
    path: PathBuf,
    workspace: PathBuf,
    project_key: String,
}
impl NotesTool {
    pub(crate) fn new(workspace: &std::path::Path) -> Self {
        let identity = crate::platform::workspace_store::repo_identity(workspace);
        Self {
            path: notes_path(workspace),
            workspace: identity.root,
            project_key: identity.key,
        }
    }
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf, workspace: &std::path::Path) -> Self {
        let identity = crate::platform::workspace_store::repo_identity(workspace);
        Self {
            path,
            workspace: identity.root,
            project_key: identity.key,
        }
    }

    fn load(&self) -> Option<NotesRecord> {
        let raw = std::fs::read_to_string(&self.path).ok()?;
        let mut record = serde_json::from_str::<NotesRecord>(&raw).ok()?;
        (record.schema == NOTES_SCHEMA
            && record.workspace == self.workspace
            && record.project_key == self.project_key)
            .then(|| {
                if record.entries.is_empty() && !record.notes.is_empty() {
                    record.entries = record
                        .notes
                        .iter()
                        .map(|text| NoteEntry {
                            id: note_id(text),
                            text: text.clone(),
                            supersedes: None,
                        })
                        .collect();
                }
                record
            })
    }

    fn save(&self, entries: Vec<NoteEntry>) -> Result<(), String> {
        if self.path.exists() && self.load().is_none() {
            return Err("notes file is legacy, malformed, or belongs to another project".into());
        }
        let notes: Vec<String> = entries.iter().map(|e| e.text.clone()).collect();
        let record = NotesRecord {
            schema: NOTES_SCHEMA.to_string(),
            workspace: self.workspace.clone(),
            project_key: self.project_key.clone(),
            notes,
            entries,
        };
        let bytes = serde_json::to_vec_pretty(&record).map_err(|e| format!("encode notes: {e}"))?;
        crate::platform::workspace_store::write_private_atomic(&self.path, &bytes)
            .map_err(|error| format!("persist notes: {error}"))
    }
}
impl Tool for NotesTool {
    fn name(&self) -> &str {
        "notes"
    }
    fn def(&self) -> ToolDef {
        let mut definition = crate::agent::harness::core_catalog::baseline_def("notes");
        if let Some(arr) = definition
            .params
            .pointer_mut("/properties/action/enum")
            .and_then(|v| v.as_array_mut())
            && !arr.iter().any(|v| v.as_str() == Some("replace"))
        {
            arr.push(serde_json::json!("replace"));
        }
        if let Some(props) = definition
            .params
            .pointer_mut("/properties")
            .and_then(|v| v.as_object_mut())
        {
            props.entry("supersedes").or_insert_with(|| {
                serde_json::json!({
                    "type": "string",
                    "description": "id of an existing note to supersede when action=replace"
                })
            });
        }
        definition
    }
    fn call(&self, args: &Value) -> Result<String, String> {
        match args["action"].as_str().unwrap_or("list") {
            "list" => {
                let entries = self
                    .load()
                    .map(|record| record.entries)
                    .unwrap_or_default();
                if entries.is_empty() {
                    Ok("(no notes)".to_string())
                } else {
                    Ok(entries
                        .into_iter()
                        .map(|entry| format!("- {} [id:{}]", entry.text, entry.id))
                        .collect::<Vec<_>>()
                        .join("\n"))
                }
            }
            "add" => {
                let text = args["text"].as_str().ok_or("missing 'text'")?.trim();
                if text.is_empty() {
                    return Err("'text' must not be empty".to_string());
                }
                let mut entries = self
                    .load()
                    .map(|record| record.entries)
                    .unwrap_or_default();
                let id = note_id(text);
                if entries.iter().any(|e| e.id == id && e.text == text) {
                    return Ok(format!("already noted [id:{id}] → {}", self.path.display()));
                }
                entries.push(NoteEntry {
                    id: id.clone(),
                    text: text.to_string(),
                    supersedes: None,
                });
                self.save(entries)?;
                Ok(format!("noted [id:{id}] → {}", self.path.display()))
            }
            "replace" => {
                let supersedes = args["supersedes"]
                    .as_str()
                    .ok_or("missing 'supersedes'")?
                    .trim();
                if supersedes.is_empty() {
                    return Err("'supersedes' must not be empty".to_string());
                }
                let text = args["text"].as_str().ok_or("missing 'text'")?.trim();
                if text.is_empty() {
                    return Err("'text' must not be empty".to_string());
                }
                let mut entries = self
                    .load()
                    .map(|record| record.entries)
                    .unwrap_or_default();
                let Some(pos) = entries.iter().position(|e| e.id == supersedes) else {
                    return Err(format!("no note with id {supersedes:?}"));
                };
                let new_id = note_id(text);
                entries[pos] = NoteEntry {
                    id: new_id.clone(),
                    text: text.to_string(),
                    supersedes: Some(supersedes.to_string()),
                };
                let mut seen_new = false;
                entries.retain(|e| {
                    if e.id == new_id && e.text == text {
                        if seen_new {
                            return false;
                        }
                        seen_new = true;
                    }
                    true
                });
                self.save(entries)?;
                Ok(format!(
                    "replaced {supersedes} → [id:{new_id}] {}",
                    self.path.display()
                ))
            }
            "clear" if self.path.exists() && self.load().is_none() => {
                Err("refusing to clear notes owned by another project or legacy state".to_string())
            }
            "clear" => match std::fs::remove_file(&self.path) {
                Ok(()) => Ok("notes cleared".to_string()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    Ok("notes already empty".to_string())
                }
                Err(e) => Err(format!("clear notes: {e}")),
            },
            other => Err(format!(
                "unknown action {other:?} (use list|add|replace|clear)\n{}",
                crate::agent::harness::book::d467_receipts::NOTES_ACTIONS.cells()
            )),
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/tools/plan__tests.rs"]
mod tests;
