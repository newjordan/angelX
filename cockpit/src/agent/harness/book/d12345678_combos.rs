//! ⣿ (dots 1-2-3-4-5-6-7-8, Volume X) — Braille Legend Combos:
//! single-stamp multi-discipline chords that collapse multiple speed,
//! precision, cache-protection, and recovery moves into one two-cell stamp.
//!
//! Each combo's pages are live braille warpath chords (`⠺⠉`, `⠍⠙`, `⠧⠊`, …)
//! that `ledger://⣿<digit>` automatically expands through the active catalog,
//! while `book::introduction` introduces the combo's signal and action once
//! on first sighting so every subsequent stamp rides as two braille cells.

use super::{Primary, Route, Sub};

pub(crate) const CELL: char = '⣿';

/// `⣿⠁` — fan out independent reads/searches into one parallel hop.
pub(crate) const PARALLEL_FAN: Route = Route::new(CELL, '⠁');
/// `⣿⠃` — map once with exact range, patch cleanly in one call, verify narrowly.
pub(crate) const SURGICAL_PATCH: Route = Route::new(CELL, '⠃');
/// `⣿⠉` — tests are green after edits: close immediately with a compact receipt.
pub(crate) const GREEN_STOP: Route = Route::new(CELL, '⠉');
/// `⣿⠙` — repeated unchanged read folded: stop re-reading, pivot to edit or test.
pub(crate) const CACHE_LOCK: Route = Route::new(CELL, '⠙');
/// `⣿⠑` — repeated red run: isolate one failing case or neighbor before editing again.
pub(crate) const NARROW_PROBE: Route = Route::new(CELL, '⠑');
/// `⣿⠋` — 4-discipline Pareto frontier sprint chord (fan-out + patch + verify + stop).
pub(crate) const KRYPTON_SPRINT: Route = Route::new(CELL, '⠋');
/// `⣿⠛` — high-signal compact delivery with zero intermediate dead-end narration.
pub(crate) const COMPACT_RECEIPT: Route = Route::new(CELL, '⠛');
/// `⣿⠓` — confirm narrow behavior test + static/type health without redundant rebuilds.
pub(crate) const PARALLEL_VERIFY: Route = Route::new(CELL, '⠓');

/// Compose a concise multi-combo warpath stamp (up to 3 combo routes, 6 cells).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn chord(routes: &[Route]) -> String {
    routes
        .iter()
        .take(3)
        .map(|route| route.cells())
        .collect::<Vec<_>>()
        .join("")
}

pub(crate) const PRIMARY: Primary = Primary {
    cell: CELL,
    name: "combos",
    surface: "compound speed, precision, cache-lock, and recovery chords — single-stamp multi-discipline plays",
    subs: &[
        Sub {
            route: PARALLEL_FAN,
            name: "parallel-fan",
            signal: "parallel recon chord: independent reads or searches can share one hop",
            action: "emit every independent read_file, grep, glob, or symbol lookup in one tool batch (read-only segments run concurrently even in guarded mode)",
            ideas: "- One fan-out hop replaces 4-6 serial round trips, cutting wall time and keeping the cached prefix hot.",
            pages: &["⠺⠉", "⠺⠛", "⠍⠑"],
        },
        Sub {
            route: SURGICAL_PATCH,
            name: "surgical-patch",
            signal: "surgical edit chord: map once, patch cleanly, verify narrowly",
            action: "read the exact target range with line tags, apply the complete change in one multi_edit or apply_patch call, then run the narrowest test",
            ideas: "- Guessing around a missed anchor costs extra hops; one tight read plus one complete patch lands cleanly on the first pass.",
            pages: &["⠍⠉", "⠍⠙"],
        },
        Sub {
            route: GREEN_STOP,
            name: "green-stop",
            signal: "green-stop chord: target tests passed after edits and deliverables are complete",
            action: "close now with a concise 3-5 line receipt naming edited files and verified checks",
            ideas: "- Cosmetic passes, unasked lint sweeps, and walls of prose after green burn wall time and output tokens without improving accuracy.",
            pages: &["⠺⠓", "⠺⠙", "⠟⠋"],
        },
        Sub {
            route: CACHE_LOCK,
            name: "cache-lock",
            signal: "cache-lock chord: a repeated read returned identical bytes and was folded to protect prompt cache",
            action: "reuse the file already in context and pivot to the edit or verification step instead of re-reading",
            ideas: "- Unchanged re-reads burn a full model hop and bloat context; the bytes in the earlier tool result are already current.",
            pages: &["⡨⠃⠃", "⠺⠛"],
        },
        Sub {
            route: NARROW_PROBE,
            name: "narrow-probe",
            signal: "narrow-probe chord: consecutive runs failed on the same target",
            action: "restate the single failing invariant, inspect a working neighbor or isolate one failing test case before editing again",
            ideas: "- Re-running the full suite blindly hides the root cause; one isolated reproduction cuts diagnosis hops in half.",
            pages: &["⠟⠙", "⠟⠑", "⠧⠁"],
        },
        Sub {
            route: KRYPTON_SPRINT,
            name: "krypton-sprint",
            signal: "krypton-sprint chord: frontier speed, accuracy, and token-efficiency loop",
            action: "fan out reads in hop 1, apply the complete edit in hop 2, run the targeted test in hop 3, and stop at green with a compact receipt",
            ideas: "- Winning speed, accuracy, and cost together comes from collapsing unnecessary hops while keeping every claim backed by one real check.",
            pages: &["⠍⠁", "⠺⠉", "⠧⠚", "⠺⠓"],
        },
        Sub {
            route: COMPACT_RECEIPT,
            name: "compact-receipt",
            signal: "compact-receipt chord: high-density delivery with zero filler",
            action: "state what changed, which verification command passed, and any open risk — skip narration of intermediate dead ends",
            ideas: "- Concise receipts trim output-token latency and let operators and evaluators verify results immediately.",
            pages: &["⠵⠉", "⠵⠋", "⠍⠛"],
        },
        Sub {
            route: PARALLEL_VERIFY,
            name: "parallel-verify",
            signal: "parallel-verify chord: confirm behavior and build health together after a multi-file edit",
            action: "run the narrow behavior test and targeted type/lint check without redundant full-repo rebuilds",
            ideas: "- Catching type or boundary regressions in the same verification phase prevents a second repair cycle.",
            pages: &["⠧⠊", "⠍⠙"],
        },
    ],
};
