//! The Claude seat profile: pages the first-party Anthropic seats
//! (`ANGEL_DRIVER=anthropic` and `claude-opus-5-5`) are never sent.
//!
//! Claude declines a request that orders its reasoning written out as visible
//! text (`stop_reason: refusal`, category `reasoning_extraction`), and two
//! pages order a line written before every tool call: [`OMITTED`]. The seat
//! leaves them out wherever the book reaches it: the introductions of the
//! system prompt's type, of a warpath, an advice turn or a re-introduction
//! after compaction ([`omitting`], around `introduction::introductions`), and
//! its ledger reads ([`strip_ledger_reads`]). A page is left out whole, never
//! reworded, and the pages after it keep their addresses. Every other seat
//! hears the book unchanged. `ANGEL_SEAT_PROFILE=0` sends the pages.

use super::{ResolvedSub, Route, ledger, m_method, w_workflow};
use crate::agent::club::{ChatMsg, ChatRole};
use std::cell::Cell;

pub(crate) const OMITTED: &[(Route, usize)] =
    &[(m_method::REPAIR_BATCH, 3), (w_workflow::RESPONSE, 1)];

/// Clean GLM seat profile (`ANGEL_GLM_CLEAN_SEAT=1`): strips irrelevant
/// competition-loop submission boilerplate from `m_method::RAPID` and the
/// forced per-tool-call caveman line from `w_workflow::RESPONSE` /
/// `m_method::REPAIR_BATCH`.
pub(crate) const OMITTED_GLM: &[(Route, usize)] = &[
    (m_method::RAPID, 2),
    (m_method::RAPID, 3),
    (m_method::RAPID, 4),
    (m_method::RAPID, 5),
    (m_method::REPAIR_BATCH, 3),
    (w_workflow::RESPONSE, 1),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeatFilter {
    None,
    Claude,
    GlmClean,
}

thread_local! {
    static ACTIVE: Cell<SeatFilter> = const { Cell::new(SeatFilter::None) };
}

pub(crate) fn enabled() -> bool {
    crate::agent::harness::env_flag("ANGEL_SEAT_PROFILE", true)
}

pub(crate) fn glm_clean_enabled() -> bool {
    crate::agent::harness::env_flag("ANGEL_GLM_CLEAN_SEAT", false)
}

fn with_filter<T>(filter: SeatFilter, f: impl FnOnce() -> T) -> T {
    struct Restore(SeatFilter);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE.with(|active| active.set(self.0));
        }
    }
    let _restore = Restore(ACTIVE.with(|active| active.replace(filter)));
    f()
}

pub(crate) fn omitting<T>(f: impl FnOnce() -> T) -> T {
    with_filter(SeatFilter::Claude, f)
}

pub(crate) fn omitting_glm<T>(f: impl FnOnce() -> T) -> T {
    with_filter(SeatFilter::GlmClean, f)
}

pub(crate) fn omitted(route: Route, text: &str) -> bool {
    let table = match ACTIVE.with(Cell::get) {
        SeatFilter::None => return false,
        SeatFilter::Claude => OMITTED,
        SeatFilter::GlmClean => OMITTED_GLM,
    };
    table
        .iter()
        .any(|&(omit, index)| omit == route && book_page(omit, index) == Some(text))
}

pub(crate) fn kept(sub: &ResolvedSub) -> impl Iterator<Item = &str> + '_ {
    sub.pages.iter().filter(|page| !omitted(sub.route, page))
}

fn book_page(route: Route, index: usize) -> Option<&'static str> {
    super::primary(route.primary)?
        .subs
        .iter()
        .find(|sub| sub.route == route)?
        .pages
        .get(index)
        .copied()
}

fn strip_ledger_reads_for(
    table: &[(Route, usize)],
    messages: &[ChatMsg],
    outbound: &mut [serde_json::Value],
) {
    let lines: Vec<String> = table
        .iter()
        .filter_map(|&(route, index)| {
            Some(ledger::page_line(route, index, book_page(route, index)?))
        })
        .collect();
    let left_out = |line: &str| lines.iter().any(|page| page == line);
    for (message, wire) in messages.iter().zip(outbound.iter_mut()) {
        if message.role != ChatRole::Tool {
            continue;
        }
        let Some(text) = wire["content"].as_str() else {
            continue;
        };
        if text.split('\n').any(left_out) {
            let kept = text
                .split('\n')
                .filter(|line| !left_out(line))
                .collect::<Vec<_>>()
                .join("\n");
            wire["content"] = serde_json::Value::String(kept);
        }
    }
}

pub(crate) fn strip_ledger_reads(messages: &[ChatMsg], outbound: &mut [serde_json::Value]) {
    strip_ledger_reads_for(OMITTED, messages, outbound);
}

pub(crate) fn strip_ledger_reads_glm(messages: &[ChatMsg], outbound: &mut [serde_json::Value]) {
    strip_ledger_reads_for(OMITTED_GLM, messages, outbound);
}

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/book__claude_seat_tests.rs"]
mod tests;
