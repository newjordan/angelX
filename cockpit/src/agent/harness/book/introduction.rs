//! The introduction: every route is introduced once, in English, where the
//! model first sees its stamp; after that the stamp rides alone.
//!
//! A model does not know the book. Measured on the braille-only wire, a local
//! Qwen and Sonnet both walked past every stamp without reading one, and a
//! model told to read them spent turns doing it. So the wire introduces each
//! stamp the first time it appears in the conversation, beside it, in the
//! fewest English words that carry it:
//!
//! - a personality type (`⠽`) is the model's core instructions: its routes'
//!   pages, verbatim, once;
//! - a page is its sentence;
//! - a route is its signal and its action, or its pages when it has no action
//!   and they are few and short (a larger route's pages are introduced one by
//!   one, as their own stamps appear);
//! - a voiced route (`VOICED`, the advisories carried over from 0.1.6) is all
//!   its pages, whatever their length, in their own second-person words.
//!
//! The first introduction opens with [`LEAD`], the one standing direction in
//! English. After that the cells ride alone; `ledger://` still decodes the
//! full text on demand, and a stamp the model decoded itself needs no
//! introduction while that reading stands whole in the conversation.
//!
//! The introductions are appended to the outbound copy of a message only: the
//! history is untouched. Each is a pure function of the messages up to and
//! including its own, so the text a message carries never changes on a later
//! request and the cached prefix never moves. A conversation compacted past a
//! stamp's first sight, or a reading of it since elided, introduces it again
//! at its next appearance, so a model swapped in mid-run never meets a bare
//! stamp.

use super::{DIGITS, ResolvedSub, claude_seat, ledger, y_types};
use crate::agent::club::{ChatMsg, ChatRole};

pub(crate) const LEAD: &str = "Braille from the harness names the situation you are in. Each stamp is \
     introduced once in English where it first appears; after that it rides as its cells alone. Act \
     on it; `read_file ledger://<cells>` gives a route's full text. ⚠ draws attention to advisory \
     evidence; it never stops research. A model/context handoff reintroduces used signal legends.";

const SHORT_PAGES: usize = 4;
const SHORT_PAGES_CHARS: usize = 400;

/// Loop, contract, checkpoint, and mode routes emitted as bare 2-cell stamps
/// whose pages exceed the `SHORT_PAGES`/`SHORT_PAGES_CHARS` heuristic and must
/// still be introduced in full on first sight.
const FULL_INTRO: &[super::Route] = &[
    super::er_loop::WORKER,
    super::er_loop::PIVOT,
    super::er_loop::CONTRACT,
    super::er_loop::PODRACE,
    super::st_connected::REASONING_CONTRACT,
    super::ou_checkpoints::BLOCKED,
    super::ou_checkpoints::OVERDUE,
    super::ou_checkpoints::DONE_SELF,
    super::d45_iteration::PODRACE_STALL,
    super::d6_long_run::RECOVERY_CONTRACT,
    super::d6_long_run::HANDOFF,
    super::d6_long_run::SEQUENCE,
    super::ow_ledgers::RL,
    super::ow_ledgers::LOOP_RESEARCH,
    super::r_relentless::SOLO,
];

fn introduces_in_full(route: super::Route) -> bool {
    super::is_voiced(route) || FULL_INTRO.contains(&route)
}

pub(crate) fn enabled() -> bool {
    crate::agent::harness::env_flag("ANGEL_BOOK_INTRO", true)
}

fn every_sighting() -> bool {
    std::env::var("ANGEL_BOOK_INTRO").is_ok_and(|value| value.trim() == "every")
}

pub(crate) fn introduced<'a>(
    messages: &'a [ChatMsg],
    tools: &[crate::agent::club::ToolDef],
) -> std::borrow::Cow<'a, [ChatMsg]> {
    introduced_standing(messages, tools, None).0
}

pub(crate) fn introduced_standing<'a>(
    messages: &'a [ChatMsg],
    tools: &[crate::agent::club::ToolDef],
    standing: Option<&str>,
) -> (std::borrow::Cow<'a, [ChatMsg]>, Option<String>) {
    let mut standing_text = standing.map(str::to_string);
    if !enabled() || !tools.iter().any(|tool| tool.name == "read_file") {
        return (std::borrow::Cow::Borrowed(messages), standing_text);
    }
    let at = messages
        .iter()
        .take_while(|message| message.role == ChatRole::System)
        .count();
    let mut outbound: Option<Vec<ChatMsg>> = None;
    for (index, intro) in introductions_at(
        messages,
        standing.map(|text| (at, text)),
        every_sighting(),
        &schema_text(tools),
    ) {
        if index == at
            && let Some(text) = standing_text.as_mut()
        {
            text.push_str("\n\n");
            text.push_str(&intro);
            continue;
        }
        let index = if standing.is_some() && index > at {
            index - 1
        } else {
            index
        };
        let outbound = outbound.get_or_insert_with(|| messages.to_vec());
        if let Some(message) = outbound.get_mut(index) {
            message.content = format!("{}\n\n{intro}", message.content).into();
        }
    }
    let messages = outbound.map_or(
        std::borrow::Cow::Borrowed(messages),
        std::borrow::Cow::Owned,
    );
    (messages, standing_text)
}

#[derive(Default)]
struct Known {
    exact: Vec<ledger::Address>,
    full: Vec<ledger::Address>,
}

impl Known {
    fn covers(&self, address: &ledger::Address) -> bool {
        self.exact.contains(address)
            || self
                .full
                .iter()
                .any(|known| known.primary == address.primary && known.section == address.section)
    }

    fn note(&mut self, address: ledger::Address) {
        if !self.exact.contains(&address) {
            self.exact.push(address);
        }
    }

    fn note_full(&mut self, address: ledger::Address) {
        let section = ledger::Address {
            page: None,
            ..address
        };
        if !self.full.contains(&section) {
            self.full.push(section);
        }
    }
}

pub(crate) fn introductions(
    messages: &[ChatMsg],
    standing: Option<(usize, &str)>,
) -> Vec<(usize, String)> {
    introductions_at(messages, standing, every_sighting(), "")
}

fn introductions_at(
    messages: &[ChatMsg],
    standing: Option<(usize, &str)>,
    every: bool,
    schema: &str,
) -> Vec<(usize, String)> {
    let mut known = Known::default();
    let mut led = false;
    let mut ledger_reads: Vec<(&str, &str)> = Vec::new();
    let mut out = Vec::new();
    let mut offset = 0;
    let schema_at = standing.map(|(at, _)| at).unwrap_or(0);
    if let Some(intro) = introduce(schema, &mut known, &mut led) {
        out.push((schema_at, intro));
    }
    for (index, message) in messages.iter().enumerate() {
        if every {
            known = Known::default();
        }
        if let Some((at, text)) = standing
            && at == index
        {
            if let Some(intro) = introduce(text, &mut known, &mut led) {
                out.push((at, intro));
            }
            offset = 1;
        }
        if message.role == ChatRole::Assistant {
            for call in message.tool_calls.iter() {
                if let Some(cells) = ledger_read(call) {
                    ledger_reads.push((call.id.as_str(), cells));
                }
            }
            continue;
        }
        if message.role == ChatRole::Harness && super::continuity::is_handoff(&message.content) {
            known = Known::default();
            if let Some(intro) = introduce(schema, &mut known, &mut led) {
                out.push((index + offset, intro));
            }
        }
        if message.role == ChatRole::Tool
            && let Some(read) = message
                .tool_call_id
                .as_deref()
                .and_then(|id| ledger_reads.iter().position(|(read, _)| *read == id))
        {
            let (_, cells) = ledger_reads.swap_remove(read);
            let addresses = ledger::addresses(cells).unwrap_or_default();
            if !elided(&message.content)
                && addresses.iter().all(|address| {
                    let prefix = format!("{} ", cells_of(address));
                    message
                        .content
                        .lines()
                        .any(|line| line.starts_with(&prefix))
                })
            {
                for address in addresses {
                    if address.page.is_some() {
                        known.note(address);
                    } else {
                        known.note_full(address);
                    }
                }
                continue;
            }
        }
        if let Some(intro) = introduce(&message.content, &mut known, &mut led) {
            out.push((index + offset, intro));
        }
    }
    if let Some((at, text)) = standing
        && at >= messages.len()
        && let Some(intro) = introduce(text, &mut known, &mut led)
    {
        out.push((at, intro));
    }
    out
}

pub(crate) fn apply(outbound: &mut [serde_json::Value], introductions: Vec<(usize, String)>) {
    for (index, intro) in introductions {
        let Some(wire) = outbound.get_mut(index) else {
            continue;
        };
        match &mut wire["content"] {
            serde_json::Value::String(text) => {
                text.push_str("\n\n");
                text.push_str(&intro);
            }
            serde_json::Value::Array(parts) => {
                if let Some(slot) = parts
                    .iter_mut()
                    .find(|part| part["type"] == "text")
                    .and_then(|part| part.get_mut("text"))
                {
                    let joined = format!("{}\n\n{intro}", slot.as_str().unwrap_or_default());
                    *slot = serde_json::Value::String(joined);
                }
            }
            _ => {}
        }
    }
}

fn schema_text(tools: &[crate::agent::club::ToolDef]) -> String {
    let mut out = String::new();
    for tool in tools {
        out.push_str(&tool.description);
        out.push('\n');
        push_schema_strings(&tool.params, &mut out);
    }
    out
}

fn push_schema_strings(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::String(text) => {
            out.push_str(text);
            out.push('\n');
        }
        serde_json::Value::Array(items) => {
            for item in items {
                push_schema_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values() {
                push_schema_strings(item, out);
            }
        }
        _ => {}
    }
}

fn introduce(text: &str, known: &mut Known, led: &mut bool) -> Option<String> {
    let mut lines = Vec::new();
    for address in stamps_in(text) {
        if known.covers(&address) {
            continue;
        }
        if let Some(entry) = entry(&address, known) {
            lines.push(entry);
        }
    }
    if lines.is_empty() {
        return None;
    }
    if !*led {
        lines.insert(0, LEAD.to_string());
        *led = true;
    }
    Some(lines.join("\n"))
}

fn entry(address: &ledger::Address, known: &mut Known) -> Option<String> {
    let sub = sub_of(address)?;
    let cells = cells_of(address);
    if let Some(page) = address.page {
        let index = DIGITS.iter().position(|digit| *digit == page)?;
        let text = sub.pages.get(index)?;
        if claude_seat::omitted(sub.route, text) {
            return None;
        }
        known.note(*address);
        return Some(format!(
            "{cells} {}",
            super::profile_text(&sub, &unslotted(text))
        ));
    }
    if address.primary == y_types::CELL {
        known.note_full(*address);
        let mut paragraphs = Vec::new();
        for page in sub.pages.iter() {
            for inner in ledger::addresses(page).unwrap_or_default() {
                if known.covers(&inner) {
                    continue;
                }
                if let Some(text) = pages_of(&inner) {
                    paragraphs.push(text);
                }
                known.note_full(inner);
            }
        }
        return Some(format!("{cells}\n{}", paragraphs.join("\n")));
    }
    if introduces_in_full(sub.route) {
        known.note(*address);
        let pages = claude_seat::kept(&sub).map(unslotted).collect::<Vec<_>>();
        return Some(format!(
            "{cells} {}",
            super::profile_text(&sub, &pages.join(" "))
        ));
    }
    known.note(*address);
    let mut line = format!("{cells} {}", super::displayed_signal(&sub));
    if !sub.action.is_empty() {
        line.push_str(&format!(" → {}", sub.action));
    } else if !sub.pages.is_empty()
        && sub.pages.len() <= SHORT_PAGES
        && sub
            .pages
            .iter()
            .map(|page| page.chars().count())
            .sum::<usize>()
            <= SHORT_PAGES_CHARS
        && !sub.pages.iter().any(ledger::is_warpath_line)
    {
        let pages = claude_seat::kept(&sub).map(unslotted).collect::<Vec<_>>();
        line.push_str(&format!(": {}", pages.join(" ")));
        known.note_full(*address);
    }
    Some(line)
}

fn pages_of(address: &ledger::Address) -> Option<String> {
    let sub = sub_of(address)?;
    match address.page {
        Some(page) => {
            let index = DIGITS.iter().position(|digit| *digit == page)?;
            sub.pages
                .get(index)
                .filter(|text| !claude_seat::omitted(sub.route, text))
                .map(|text| super::profile_text(&sub, &unslotted(text)))
        }
        None => Some(super::profile_text(
            &sub,
            &claude_seat::kept(&sub)
                .map(unslotted)
                .collect::<Vec<_>>()
                .join(" "),
        )),
    }
}

fn unslotted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        if tail.starts_with('{')
            && let Some(close) = tail.find("}}")
        {
            out.push_str(&rest[open..open + 1 + close + 2]);
            rest = &tail[close + 2..];
            continue;
        }
        match tail.find('}') {
            Some(close)
                if tail[..close]
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch == '_') =>
            {
                out.push('…');
                rest = &tail[close + 1..];
            }
            _ => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn stamps_in(text: &str) -> Vec<ledger::Address> {
    let mut out: Vec<ledger::Address> = Vec::new();
    let mut run = String::new();
    let mut run_opens = false;
    let mut previous: [char; 2] = ['\n', '\n'];
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ledger::is_cell(ch) {
            if run.is_empty() {
                run_opens = matches!(
                    previous[1],
                    '\n' | '[' | super::l_loops::WARNING | super::d12467_sloptomizer::ATTENTION
                ) || (previous[0] == '\\' && previous[1] == 'n')
                    || (previous[0] == ':' && previous[1] == '"');
            }
            run.push(ch);
        } else if !run.is_empty() {
            if run_opens {
                for address in ledger::addresses(&run).unwrap_or_default() {
                    if sub_of(&address).is_some_and(|sub| page_exists(&sub, &address))
                        && !out.contains(&address)
                    {
                        out.push(address);
                    }
                }
            }
            run.clear();
        }
        previous = [previous[1], ch];
    }
    out
}

fn elided(content: &str) -> bool {
    let mark = format!("[{}", super::d467_receipts::ELISION.cells());
    content.contains(&mark)
}

fn ledger_read(call: &crate::agent::club::ToolCall) -> Option<&str> {
    if call.name != "read_file" {
        return None;
    }
    call.args
        .get("path")?
        .as_str()?
        .trim_start()
        .strip_prefix(ledger::SCHEME)
}

fn sub_of(address: &ledger::Address) -> Option<ResolvedSub> {
    let route = super::Route::new(address.primary, address.section?);
    super::find(route)
}

fn page_exists(sub: &ResolvedSub, address: &ledger::Address) -> bool {
    address.page.is_none_or(|page| {
        DIGITS
            .iter()
            .position(|digit| *digit == page)
            .is_some_and(|index| index < sub.pages.len())
    })
}

fn cells_of(address: &ledger::Address) -> String {
    [Some(address.primary), address.section, address.page]
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/cockpit/harness/book__introduction_tests.rs"]
mod tests;
