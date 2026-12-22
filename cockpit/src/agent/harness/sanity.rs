//! Mechanical sanity check: dependency-free structural drift detection.
//!
//! Ported from the opencode ECC harness `plugins/sanity-check.js` (see
//! lazarus-parity-memory knowledge/angel-harness-scan-2026-12.md). Never
//! invokes LLMs; never breaks a session — every finding is a string, and the
//! caller decides what to do with it. Checks:
//!
//! - every registered tool has a baseline catalog definition,
//! - no two registered tools share a name,
//! - every baseline definition has a non-empty description.

use std::collections::HashSet;

use super::core_catalog;

/// Findings, one per line. Empty means structurally sound.
pub(crate) fn structural_report(tool_names: &[String]) -> Vec<String> {
    let mut findings = Vec::new();
    let mut seen = HashSet::new();
    for name in tool_names {
        if !seen.insert(name.clone()) {
            findings.push(format!("duplicate tool name: {name}"));
        }
        if !core_catalog::has_baseline(name) {
            findings.push(format!("tool `{name}` has no baseline catalog definition"));
        }
    }
    for name in core_catalog::baseline_names() {
        let def = core_catalog::baseline_def(&name);
        if def.description.trim().is_empty() {
            findings.push(format!("baseline definition `{name}` has an empty description"));
        }
    }
    findings
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/harness/sanity__tests.rs"]
mod tests;