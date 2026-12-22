//! Loop veto: rejects looping tool calls with a model-visible message.
//!
//! Ported from the opencode ECC harness `plugins/loop-guard.js` (see
//! lazarus-parity-memory knowledge/angel-harness-scan-2026-12.md). Rules:
//!
//! - **repeat** — the identical call (same tool, same canonicalized args)
//!   runs `repeat_threshold` times in a row.
//! - **cycle** — a short call pattern (length 2 or 3) repeats
//!   `cycle_threshold` times.
//! - **hardcap** — a per-session tool-call budget is exhausted.
//!
//! Signatures are FNV-1a hashes of the canonicalized args, so long inputs
//! never collide from truncation and no raw input is retained. The veto is
//! returned as an ordinary tool error, which the model sees and can act on.

use std::collections::VecDeque;

const SIG_HISTORY: usize = 12;
const DEFAULT_REPEAT_THRESHOLD: usize = 3;
const DEFAULT_CYCLE_THRESHOLD: usize = 3;
const DEFAULT_HARD_CAP: usize = 600;
const CYCLE_LENGTHS: [usize; 2] = [2, 3];

fn fnv1a(str: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in str.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn signature(tool: &str, args: &serde_json::Value) -> String {
    let canonical = serde_json::to_string(args).unwrap_or_default();
    format!("{tool}\u{0}{:08x}", fnv1a(&canonical))
}

fn ordinal(n: usize) -> String {
    let suffix = match n % 100 {
        11..=13 => "th",
        _ => match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!("{n}{suffix}")
}

#[derive(Debug)]
pub(crate) struct LoopGuard {
    sigs: VecDeque<String>,
    executed: usize,
    repeat_threshold: usize,
    cycle_threshold: usize,
    hard_cap: usize,
}

impl Default for LoopGuard {
    fn default() -> Self {
        Self {
            sigs: VecDeque::with_capacity(SIG_HISTORY),
            executed: 0,
            repeat_threshold: DEFAULT_REPEAT_THRESHOLD,
            cycle_threshold: DEFAULT_CYCLE_THRESHOLD,
            hard_cap: DEFAULT_HARD_CAP,
        }
    }
}

impl LoopGuard {
    /// Returns `Some(message)` when the call must be vetoed. Records the call
    /// when allowed.
    pub(crate) fn evaluate(&mut self, tool: &str, args: &serde_json::Value) -> Option<String> {
        if self.hard_cap > 0 && self.executed >= self.hard_cap {
            return Some(format!(
                "loop-guard[hardcap]: per-session tool-call budget ({}) exhausted. Do not call more tools; write your final answer now.",
                self.hard_cap
            ));
        }
        let sig = signature(tool, args);
        let n = self.repeat_threshold;
        if self.sigs.len() >= n - 1 && self.sigs.iter().rev().take(n - 1).all(|s| *s == sig) {
            return Some(format!(
                "loop-guard[repeat]: identical `{tool}` call has run {} times in a row; this would be the {}. Stop repeating it — change the arguments, try a different tool, or state the problem in your reply.",
                n - 1,
                ordinal(n)
            ));
        }
        for &p in &CYCLE_LENGTHS {
            let need = (self.cycle_threshold - 1) * p;
            if self.sigs.len() < need {
                continue;
            }
            let win: Vec<&String> = self.sigs.iter().rev().take(need).collect();
            // win is newest-first; pattern is the first p entries repeated.
            let pat = &win[..p];
            if win
                .iter()
                .enumerate()
                .all(|(i, s)| **s == *pat[i % p])
                && *win[0] == *pat[0]
            {
                return Some(format!(
                    "loop-guard[cycle]: short tool-call cycle detected (pattern length {}, {} repetition). Break the pattern — vary your approach or conclude.",
                    p,
                    ordinal(self.cycle_threshold)
                ));
            }
        }
        if self.sigs.len() == SIG_HISTORY {
            self.sigs.pop_front();
        }
        self.sigs.push_back(sig);
        self.executed += 1;
        None
    }
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/harness/loop_guard__tests.rs"]
mod tests;