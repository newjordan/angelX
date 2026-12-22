//! Capture-then-promote friction staging.
//!
//! Ported from the opencode ECC harness `plugins/pattern-capture.js` (see
//! lazarus-parity-memory knowledge/angel-harness-scan-2026-12.md). Tallies
//! repeated tool calls, edited files, and error lines per session; when a
//! pattern is seen twice it stages a candidate for human promotion. Nothing
//! auto-promotes — "a pattern seen twice is a hint, not a lesson."
//!
//! Hard-won details kept from the source: key on the whole command (not the
//! first word, which ranked `cd` 240x), and stage by event shape, not by
//! payload guessing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const STAGE_AT: usize = 2;
const ERROR_LINE_MAX: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Candidate {
    pub(crate) kind: String,
    pub(crate) key: String,
    pub(crate) count: usize,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct CaptureFile {
    pub(crate) candidates: Vec<Candidate>,
}

#[derive(Default)]
pub(crate) struct PatternCapture {
    calls: HashMap<String, usize>,
    edits: HashMap<String, usize>,
    errors: HashMap<String, usize>,
    staged: Vec<Candidate>,
}

fn fnv1a(str: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in str.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

impl PatternCapture {
    /// Record a tool call. The key is the whole canonicalized call, never a
    /// prefix of it.
    pub(crate) fn record_call(&mut self, tool: &str, args: &serde_json::Value) {
        let canonical = serde_json::to_string(args).unwrap_or_default();
        let key = format!("{tool}\u{0}{canonical}");
        Self::bump("call", &mut self.calls, &mut self.staged, key);
    }

    /// Record a file edit by path.
    pub(crate) fn record_edit(&mut self, path: &str) {
        Self::bump("edit", &mut self.edits, &mut self.staged, path.to_string());
    }

    /// Record an error line, trimmed and capped.
    pub(crate) fn record_error(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        let key: String = trimmed.chars().take(ERROR_LINE_MAX).collect();
        Self::bump("error", &mut self.errors, &mut self.staged, key);
    }

    fn bump(kind: &str, tally: &mut HashMap<String, usize>, staged: &mut Vec<Candidate>, key: String) {
        let count = tally.entry(key.clone()).or_insert(0);
        *count += 1;
        if *count == STAGE_AT && !staged.iter().any(|c| c.key == key) {
            staged.push(Candidate {
                kind: kind.to_string(),
                key,
                count: *count,
            });
        }
    }

    pub(crate) fn staged(&self) -> &[Candidate] {
        &self.staged
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let file = CaptureFile {
            candidates: self.staged.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        std::fs::write(path, bytes).map_err(|e| format!("write captures: {e}"))
    }

    pub(crate) fn load(path: &Path) -> Self {
        let mut capture = Self::default();
        if let Ok(raw) = std::fs::read_to_string(path)
            && let Ok(file) = serde_json::from_str::<CaptureFile>(&raw)
        {
            capture.staged = file.candidates;
        }
        capture
    }

    /// Human promotion: drop a staged candidate by exact key.
    pub(crate) fn promote(&mut self, key: &str) -> bool {
        let before = self.staged.len();
        self.staged.retain(|c| c.key != key);
        self.staged.len() != before
    }
}

/// Default captures file for a workspace, under the angel subdir.
pub(crate) fn captures_path(workspace: &Path) -> PathBuf {
    crate::platform::workspace_store::workspace_json_path_in(
        &crate::platform::workspace_store::angel_subdir("captures"),
        workspace,
    )
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/harness/pattern_capture__tests.rs"]
mod tests;