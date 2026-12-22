//! Mechanical sanity check: dependency-free structural drift detection.
//!
//! Never invokes LLMs and never breaks a session — every finding is returned as
//! a plain string so callers (tests or diagnostics) decide how to report it.
//! Checks:
//! - every registered tool has a baseline catalog definition,
//! - no two registered tools share a name,
//! - every baseline definition has a non-empty description.

use std::collections::HashSet;

use super::core_catalog;

/// Structural findings, one per entry. Empty means structurally sound.
#[cfg_attr(not(test), allow(dead_code))]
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
            findings.push(format!(
                "baseline definition `{name}` has an empty description"
            ));
        }
    }
    findings
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/harness/sanity__tests.rs"]
mod tests;
