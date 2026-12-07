pub(crate) mod oversized;
pub(crate) mod reflow;

use crate::ui::hud::{
    HUD_BLUE, HUD_DANGER, HUD_DIM, HUD_GOLD, HUD_PHOSPHOR, HUD_PURPLE, HUD_TEXT, HUD_VERIFIED,
};
use crate::ui::markdown;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use std::sync::Arc;

const EMPTY_STYLE: Style = Style::new();
const USER_TEXT_STYLE: Style = Style::new().fg(HUD_PHOSPHOR);
const USER_TAG_STYLE: Style = Style::new().fg(HUD_PURPLE).add_modifier(Modifier::BOLD);
const ANGEL_TAG_STYLE: Style = Style::new().fg(HUD_GOLD).add_modifier(Modifier::BOLD);
const SYSTEM_TAG_STYLE: Style = Style::new().fg(HUD_DIM);
const SYSTEM_TEXT_STYLE: Style = Style::new().fg(HUD_DIM);
const DIFF_HEADER_STYLE: Style = Style::new().fg(HUD_BLUE).add_modifier(Modifier::BOLD);
const DIFF_HUNK_STYLE: Style = Style::new().fg(HUD_GOLD);
const DIFF_ADD_STYLE: Style = Style::new().fg(HUD_VERIFIED);
const DIFF_DEL_STYLE: Style = Style::new().fg(HUD_DANGER);
const ACTIVITY_STYLE: Style = Style::new().fg(HUD_DIM);
const ACTIVITY_TOOL_STYLE: Style = Style::new().fg(HUD_BLUE);
const ACTIVITY_PASS_STYLE: Style = Style::new().fg(HUD_VERIFIED);
const ACTIVITY_FAIL_STYLE: Style = Style::new().fg(HUD_DANGER);
const ACTIVITY_META_STYLE: Style = Style::new().fg(HUD_TEXT);
const GAUGE_LOW_FILL: Style = Style::new()
    .fg(crate::ui::hud::HUD_TEXT)
    .bg(Color::Rgb(31, 58, 79));
const GAUGE_MID_FILL: Style = Style::new().fg(HUD_GOLD).bg(Color::Rgb(87, 66, 20));
const GAUGE_HOT_FILL: Style = Style::new()
    .fg(crate::ui::hud::HUD_DANGER)
    .bg(Color::Rgb(96, 30, 42));
const GAUGE_MID_AT: usize = 5;
const GAUGE_HOT_AT: usize = 9;
const COUNCIL_TAG_STYLE: Style = Style::new().fg(HUD_BLUE).add_modifier(Modifier::BOLD);
const PARTIAL_CURSOR_STYLE: Style = Style::new().fg(HUD_GOLD);
const MAX_LIVE_MARKDOWN_BYTES: usize = 32 * 1024;
const MAX_LIVE_PARTIAL_WINDOW_BYTES: usize = 16 * 1024;

#[derive(Default)]
pub struct PartialHeightCache {
    initialized: bool,
    width: usize,
    text_len: usize,
    last_line_start: usize,
    stable_rows: u32,
    height: u16,
    observed: String,
}

impl PartialHeightCache {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy)]
pub enum Role {
    User,
    Angel,
    System,
    Activity,
    Council,
}

pub struct Message {
    pub role: Role,
    pub text: Arc<str>,
}

impl Message {
    pub fn new(role: Role, text: impl Into<Arc<str>>) -> Self {
        Self {
            role,
            text: text.into(),
        }
    }
}

pub type MdRender = Option<Arc<Vec<Line<'static>>>>;

pub fn lines<'a>(
    messages: &'a [Message],
    partial: &'a str,
    thinking: bool,
    inner_width: usize,
    renders: &'a mut Vec<MdRender>,
) -> Vec<Line<'a>> {
    let live = thinking && !partial.is_empty();
    renders.clear();
    renders.reserve(messages.len() + usize::from(live));
    for message in messages {
        renders.push(message_render(message, inner_width));
    }
    if live {
        renders.push(partial_render(partial, inner_width));
    }
    let renders: &'a [MdRender] = renders;

    let mut lines: Vec<Line> =
        Vec::with_capacity(messages.len().saturating_mul(2) + usize::from(live));
    for (message, md) in messages.iter().zip(renders) {
        append_message_lines(&mut lines, message, borrowed(md), inner_width);
    }

    if live {
        append_partial_lines(&mut lines, partial, borrowed(&renders[messages.len()]));
    } else if thinking {
        let (tag, tag_style) = message_tag(Role::Angel);
        lines.push(Line::from(vec![
            Span::styled(tag, tag_style),
            Span::styled("\u{258c}", PARTIAL_CURSOR_STYLE),
        ]));
    }

    lines
}

fn message_render(message: &Message, inner_width: usize) -> MdRender {
    match message.role {
        Role::Angel if !is_plain_agent_text(&message.text) => {
            Some(markdown::render(&message.text, inner_width))
        }
        _ => None,
    }
}

fn partial_render(partial: &str, inner_width: usize) -> MdRender {
    if partial.len() > MAX_LIVE_MARKDOWN_BYTES || is_plain_agent_text(partial) {
        None
    } else {
        Some(markdown::render_partial(partial, inner_width))
    }
}

fn borrowed(md: &MdRender) -> Option<&[Line<'static>]> {
    md.as_deref().map(Vec::as_slice)
}

pub fn message_height(message: &Message, inner_width: usize) -> u16 {
    let md = message_render(message, inner_width);
    let mut tmp: Vec<Line> = Vec::new();
    append_message_lines(&mut tmp, message, borrowed(&md), inner_width);
    wrapped_height(tmp, inner_width)
}

pub fn partial_height_cached(
    cache: &mut PartialHeightCache,
    partial: &str,
    thinking: bool,
    inner_width: usize,
) -> u16 {
    if !thinking {
        cache.clear();
        return 0;
    }
    if partial.is_empty() {
        cache.clear();
        return 1;
    }
    let md = partial_render(partial, inner_width);
    if let Some(md) = md {
        cache.clear();
        let mut tmp: Vec<Line> = Vec::new();
        append_partial_lines(&mut tmp, partial, Some(md.as_slice()));
        return wrapped_height(tmp, inner_width);
    }

    if cache.initialized && cache.width == inner_width && cache.text_len == partial.len() {
        return cache.height;
    }
    let can_extend = cache.initialized
        && cache.width == inner_width
        && cache.text_len < partial.len()
        && partial.is_char_boundary(cache.text_len)
        && partial.starts_with(&cache.observed);
    if !can_extend {
        cache.clear();
        cache.initialized = true;
        cache.width = inner_width;
        cache.last_line_start = displayed_last_line_start(partial);
        cache.stable_rows = if cache.last_line_start == 0 {
            0
        } else {
            plain_segment_height(&partial[..cache.last_line_start], true, false, inner_width)
        };
        cache.observed.push_str(partial);
    } else {
        let new_last_start = displayed_last_line_start(partial);
        if new_last_start < cache.last_line_start {
            cache.clear();
            return partial_height_cached(cache, partial, thinking, inner_width);
        }
        if new_last_start > cache.last_line_start {
            cache.stable_rows = cache.stable_rows.saturating_add(plain_segment_height(
                &partial[cache.last_line_start..new_last_start],
                cache.last_line_start == 0,
                false,
                inner_width,
            ));
        }
        cache.last_line_start = new_last_start;
        cache.observed.push_str(&partial[cache.text_len..]);
    }
    cache.text_len = partial.len();
    let current_rows = plain_segment_height(
        &partial[cache.last_line_start..],
        cache.last_line_start == 0,
        true,
        inner_width,
    );
    cache.height = cache
        .stable_rows
        .saturating_add(current_rows)
        .min(u16::MAX as u32) as u16;
    cache.height
}

fn displayed_last_line_start(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let search_end = text
        .strip_suffix('\n')
        .map_or(text.len(), |without_newline| without_newline.len());
    text[..search_end].rfind('\n').map_or(0, |index| index + 1)
}

fn plain_segment_height(text: &str, first: bool, cursor: bool, inner_width: usize) -> u32 {
    let mut tmp: Vec<Line> = Vec::new();
    let (tag, tag_style) = message_tag(Role::Angel);
    append_plain_message_lines(
        &mut tmp,
        text,
        if first { tag } else { "" },
        tag_style,
        None,
    );
    if cursor && let Some(last) = tmp.last_mut() {
        last.spans.push(Span::styled(" ▌", PARTIAL_CURSOR_STYLE));
    }
    wrapped_height_u32(tmp, inner_width)
}

pub fn oversized_partial_window(partial: &str) -> Option<&str> {
    if partial.len() <= MAX_LIVE_MARKDOWN_BYTES {
        return None;
    }
    let mut start = partial.len().saturating_sub(MAX_LIVE_PARTIAL_WINDOW_BYTES);
    while start < partial.len() && !partial.is_char_boundary(start) {
        start += 1;
    }
    Some(&partial[start..])
}

pub fn plain_partial_lines(partial: &str) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    append_partial_lines(&mut lines, partial, None);
    lines
}

pub fn plain_partial_height(partial: &str, inner_width: usize) -> u16 {
    plain_segment_height(partial, true, true, inner_width).min(u16::MAX as u32) as u16
}

fn wrapped_height(lines: Vec<Line>, inner_width: usize) -> u16 {
    wrapped_height_u32(lines, inner_width).min(u16::MAX as u32) as u16
}

fn wrapped_height_u32(lines: Vec<Line>, inner_width: usize) -> u32 {
    let w = inner_width.max(1) as u16;
    if w == 0 {
        return 0;
    }
    lines.into_iter().fold(0u32, |height, line| {
        let mut cells = 0;
        let fits = line.spans.iter().all(|span| {
            cells += span.content.len();
            cells <= usize::from(w) && span.content.bytes().all(|b| (b' '..=b'~').contains(&b))
        });
        let rows = if fits {
            1
        } else {
            Paragraph::new(line)
                .wrap(Wrap { trim: false })
                .line_count(w)
        };
        height.saturating_add(rows.min(u32::MAX as usize) as u32)
    })
}

fn append_partial_lines<'a>(
    lines: &mut Vec<Line<'a>>,
    partial: &'a str,
    md: Option<&'a [Line<'static>]>,
) {
    let (tag, tag_style) = message_tag(Role::Angel);
    match md {
        Some(cached) => lines.extend(angel_message_lines(cached, tag, tag_style)),
        None => append_plain_message_lines(lines, partial, tag, tag_style, None),
    }
    if let Some(last) = lines.last_mut() {
        last.spans.push(Span::styled(" ▌", PARTIAL_CURSOR_STYLE));
    }
}

fn append_message_lines<'a>(
    lines: &mut Vec<Line<'a>>,
    message: &'a Message,
    md: Option<&'a [Line<'static>]>,
    inner_width: usize,
) {
    let (tag, tag_style) = message_tag(message.role);
    match message.role {
        Role::Angel => {
            match md {
                Some(cached) => lines.extend(angel_message_lines(cached, tag, tag_style)),
                None => append_plain_message_lines(lines, &message.text, tag, tag_style, None),
            }
            ensure_trailing_blank(lines);
        }
        Role::User => {
            let single_row = !message.text.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
                && Line::raw(format!("{tag}{}", message.text)).width() <= inner_width;
            if single_row {
                let start = lines.len();
                append_plain_message_lines(
                    lines,
                    &message.text,
                    tag,
                    tag_style,
                    Some(USER_TEXT_STYLE),
                );
                lines[start].alignment = Some(ratatui::layout::Alignment::Right);
            } else {
                lines.push(Line::from(Span::styled(tag.trim_end(), tag_style)).right_aligned());
                append_plain_message_lines(
                    lines,
                    &message.text,
                    "",
                    tag_style,
                    Some(USER_TEXT_STYLE),
                );
            }
            ensure_trailing_blank(lines);
        }
        Role::System => {
            append_system_message_lines(lines, &message.text, tag, tag_style);
        }
        Role::Activity => {
            for line in message.text.lines() {
                lines.push(activity_line(line));
            }
        }
        Role::Council => {
            append_plain_message_lines(lines, &message.text, tag, tag_style, None);
            ensure_trailing_blank(lines);
        }
    }
}

fn system_line_style(line: &str, in_diff: bool) -> Style {
    if in_diff {
        if line.starts_with("diff --git ")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
            || line.starts_with("index ")
        {
            return DIFF_HEADER_STYLE;
        }
        if line.starts_with("@@ ") {
            return DIFF_HUNK_STYLE;
        }
        if line.starts_with('+') && !line.starts_with("+++") {
            return DIFF_ADD_STYLE;
        }
        if line.starts_with('-') && !line.starts_with("---") {
            return DIFF_DEL_STYLE;
        }
    }
    SYSTEM_TEXT_STYLE
}

fn looks_like_unified_diff(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("diff --git ")
            || line.starts_with("@@ ")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
    })
}

fn append_system_message_lines<'a>(
    lines: &mut Vec<Line<'a>>,
    text: &'a str,
    tag: &'static str,
    tag_style: Style,
) {
    let in_diff = looks_like_unified_diff(text);
    if !in_diff {
        append_plain_message_lines(lines, text, tag, tag_style, Some(SYSTEM_TEXT_STYLE));
        return;
    }
    let mut split = text.split('\n');
    let first = split.next().unwrap_or("");
    let first_style = system_line_style(first, true);
    if tag.is_empty() {
        lines.push(Line::from(Span::styled(first, first_style)));
    } else {
        lines.push(Line::from(vec![
            Span::styled(tag, tag_style),
            Span::styled(first, first_style),
        ]));
    }
    for line in split {
        lines.push(Line::from(Span::styled(line, system_line_style(line, true))));
    }
}

fn activity_line<'a>(line: &'a str) -> Line<'a> {
    let Some(count) = crate::ui::views::turn_event_view::activity_gauge_count(line) else {
        let style = if line.starts_with("⚠")
            || line.contains(" failed")
            || line.contains(" error")
            || line.starts_with("✗")
        {
            ACTIVITY_FAIL_STYLE
        } else if line.starts_with("✓") || line.starts_with("✔") {
            ACTIVITY_PASS_STYLE
        } else if line.starts_with("⚙") || line.starts_with("⚒") {
            ACTIVITY_TOOL_STYLE
        } else if line.starts_with("── ") {
            ACTIVITY_META_STYLE
        } else {
            ACTIVITY_STYLE
        };
        return Line::from(vec![
            Span::styled("  ", EMPTY_STYLE),
            Span::styled(line, style),
        ]);
    };
    let fill_style = if count >= GAUGE_HOT_AT {
        GAUGE_HOT_FILL
    } else if count >= GAUGE_MID_AT {
        GAUGE_MID_FILL
    } else {
        GAUGE_LOW_FILL
    };
    let (body, chip) = line.rsplit_once(" ×").expect("gauge rows carry a count");
    let (chip, tail) = chip
        .find(" · ")
        .map_or((chip, ""), |index| chip.split_at(index));
    let full = crate::ui::views::turn_event_view::NOTICE_GAUGE_FULL;
    let chars = body.chars().count() + tail.chars().count();
    let mut remaining = (chars * count.min(full)).div_ceil(full);
    let mut paint = |text: &'a str| {
        let filled = remaining.min(text.chars().count());
        remaining = remaining.saturating_sub(filled);
        let split = text
            .char_indices()
            .nth(filled)
            .map_or(text.len(), |(index, _)| index);
        let mut spans = vec![Span::styled(&text[..split], fill_style)];
        if split < text.len() {
            spans.push(Span::styled(&text[split..], ACTIVITY_STYLE));
        }
        spans
    };
    let mut spans = vec![Span::styled("  ", EMPTY_STYLE)];
    spans.extend(paint(body));
    spans.push(Span::styled(" ×", ACTIVITY_STYLE));
    spans.push(Span::styled(
        chip,
        fill_style.bg(Color::Reset).add_modifier(Modifier::BOLD),
    ));
    if !tail.is_empty() {
        spans.extend(paint(tail));
    }
    Line::from(spans)
}

fn ensure_trailing_blank(lines: &mut Vec<Line<'_>>) {
    if lines.last().is_some_and(|line| !line.spans.is_empty()) {
        lines.push(Line::raw(""));
    }
}

fn angel_message_lines<'a>(
    cached: &'a [Line<'static>],
    tag: &'static str,
    tag_style: Style,
) -> Vec<Line<'a>> {
    let mut md_lines: Vec<Line<'a>> = cached.iter().map(borrow_line).collect();
    if md_lines.is_empty() {
        md_lines.push(Line::raw(""));
    }
    prepend_tag(&mut md_lines, tag, tag_style);
    md_lines
}

fn borrow_line<'a>(line: &'a Line<'static>) -> Line<'a> {
    Line {
        spans: line
            .spans
            .iter()
            .map(|s| Span::styled(s.content.as_ref(), s.style))
            .collect(),
        style: line.style,
        alignment: line.alignment,
    }
}

fn is_plain_agent_text(text: &str) -> bool {
    !text.as_bytes().iter().any(|byte| {
        matches!(
            byte,
            b'#' | b'*'
                | b'_'
                | b'`'
                | b'['
                | b']'
                | b'('
                | b')'
                | b'>'
                | b'<'
                | b'|'
                | b'-'
                | b'!'
                | b'$'
                | b'\\'
        )
    })
}

#[cfg(test)]
fn plain_message_lines<'a>(
    text: &'a str,
    tag: &'static str,
    tag_style: Style,
    text_style: Option<Style>,
) -> Vec<Line<'a>> {
    let mut lines = Vec::with_capacity(plain_line_capacity(text));
    append_plain_message_lines(&mut lines, text, tag, tag_style, text_style);
    lines
}

#[cfg(test)]
fn plain_line_capacity(text: &str) -> usize {
    if text.is_empty() {
        return 1;
    }
    text.as_bytes()
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

fn append_plain_message_lines<'a>(
    lines: &mut Vec<Line<'a>>,
    text: &'a str,
    tag: &'static str,
    tag_style: Style,
    text_style: Option<Style>,
) {
    let start_len = lines.len();
    for (index, line) in text.lines().enumerate() {
        let first = index == 0 && !tag.is_empty();
        let mut spans = Vec::with_capacity(if first { 2 } else { 1 });
        if first {
            spans.push(Span::styled(tag, tag_style));
        }
        spans.push(match text_style {
            Some(style) => Span::styled(line, style),
            None => Span::raw(line),
        });
        lines.push(Line::from(spans));
    }
    if lines.len() == start_len {
        if tag.is_empty() {
            lines.push(Line::raw(""));
        } else {
            lines.push(Line::from(vec![Span::styled(tag, tag_style)]));
        }
    }
}

fn message_tag(role: Role) -> (&'static str, Style) {
    match role {
        Role::User => ("you ", USER_TAG_STYLE),
        Role::Angel => ("angel ", ANGEL_TAG_STYLE),
        Role::System => ("· ", SYSTEM_TAG_STYLE),
        Role::Activity => ("", EMPTY_STYLE),
        Role::Council => ("agents ", COUNCIL_TAG_STYLE),
    }
}

fn prepend_tag(lines: &mut [Line<'_>], tag: &'static str, tag_style: Style) {
    if tag.is_empty() || lines.is_empty() {
        return;
    }
    lines[0].spans.insert(0, Span::styled(tag, tag_style));
}

#[cfg(test)]
#[path = "../../../tests/cockpit/app/transcript__wrapping_tests.rs"]
mod wrapping_tests;

#[cfg(test)]
#[path = "../../../tests/cockpit/app/transcript__tests.rs"]
mod tests;
