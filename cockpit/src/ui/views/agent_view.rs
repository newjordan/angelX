use crate::ui::agent_panel::profile::AgentProfile;
use crate::ui::hud::{
    HUD_BLUE, HUD_DIM, HUD_GOLD, HUD_PHOSPHOR, HUD_PURPLE, HUD_TEXT, HUD_VERIFIED,
};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use std::time::Duration;

/// Subsystems of the model's computer surfaced live in the Agent Bay radar and
/// Mini-World frame so the user always sees what the model is doing on its machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ComputerSubsystem {
    Read,
    Online,
    Build,
    Vision,
    Council,
    Memory,
}

impl ComputerSubsystem {
    pub(crate) const ALL: [Self; 6] = [
        Self::Read,
        Self::Online,
        Self::Build,
        Self::Vision,
        Self::Council,
        Self::Memory,
    ];

    pub(crate) const fn tag(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Online => "NET",
            Self::Build => "BUILD",
            Self::Vision => "VIS",
            Self::Council => "TEAM",
            Self::Memory => "MEM",
        }
    }

    pub(crate) const fn color(self) -> Color {
        match self {
            Self::Read => HUD_PHOSPHOR,
            Self::Online => HUD_BLUE,
            Self::Build => HUD_GOLD,
            Self::Vision => HUD_PURPLE,
            Self::Council => HUD_VERIFIED,
            Self::Memory => HUD_TEXT,
        }
    }

    pub(crate) const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ComputerActivity {
    pub(crate) subsystem: ComputerSubsystem,
    pub(crate) bay_verb: &'static str,
    pub(crate) world_badge: &'static str,
    pub(crate) landmark: &'static str,
}

fn tool_leaf(name: &str) -> &str {
    let ns = name.rsplit("__").next().unwrap_or(name);
    ns.rsplit([':', '/', '.']).next().unwrap_or(ns)
}

/// Pure, allocation-light classification of any tool call into its plain-English
/// computer activity and corresponding Mini-World landmark.
pub(crate) fn classify_computer_activity(name: &str, args_summary: &str) -> ComputerActivity {
    let leaf = tool_leaf(name).to_ascii_lowercase();
    let args = args_summary
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();

    let mk = |subsystem, bay_verb, world_badge, landmark| ComputerActivity {
        subsystem,
        bay_verb,
        world_badge,
        landmark,
    };

    if leaf == "browser" {
        return mk(ComputerSubsystem::Online, "Browsing", "ONLINE", "Gatehouse");
    }
    if leaf.contains("web")
        || leaf.contains("http")
        || leaf.contains("remote")
        || matches!(
            leaf.as_str(),
            "run"
                | "push"
                | "fetch"
                | "git_push"
                | "git_fetch"
                | "git_pull"
                | "git_clone"
                | "fleet_status"
                | "vast_instances"
        )
    {
        return mk(ComputerSubsystem::Online, "Online", "ONLINE", "Gatehouse");
    }
    if leaf == "desktop" {
        return mk(ComputerSubsystem::Vision, "Desktop", "DESKTOP", "Observatory");
    }
    if leaf == "vision_look" || leaf == "imagegen" || leaf == "video" {
        return mk(ComputerSubsystem::Vision, "Vision", "VISION", "Observatory");
    }
    if leaf.contains("science")
        || leaf.contains("literature")
        || leaf.contains("research")
        || matches!(
            leaf.as_str(),
            "arxiv"
                | "scholar"
                | "openalex"
                | "crossref"
                | "pubmed"
                | "uniprot"
                | "europepmc"
                | "graph"
                | "gpu_stat"
                | "benchmark_compare"
        )
    {
        return mk(ComputerSubsystem::Vision, "Research", "RESEARCH", "Observatory");
    }
    if leaf.contains("delegate")
        || leaf.contains("swarm")
        || leaf.contains("formation")
        || matches!(
            leaf.as_str(),
            "present"
                | "moa"
                | "consult_model"
                | "code_review"
                | "spawn"
                | "wait_agent"
                | "join_agents"
        )
    {
        return mk(ComputerSubsystem::Council, "Council", "COUNCIL", "Round Table");
    }
    if leaf.contains("memory")
        || leaf.contains("memor")
        || leaf.contains("recall")
        || leaf.contains("compact")
        || leaf.contains("deposit")
    {
        return mk(ComputerSubsystem::Memory, "Memory", "MEMORY", "Chapel");
    }
    if leaf.starts_with("git_")
        || matches!(
            leaf.as_str(),
            "git" | "git_status" | "git_log" | "git_diff" | "todo" | "notes" | "plan"
        )
    {
        return mk(ComputerSubsystem::Memory, "Git", "GIT", "Rookery");
    }
    if leaf.contains("write")
        || leaf.contains("edit")
        || leaf.contains("patch")
        || matches!(leaf.as_str(), "str_replace" | "resolve_edit")
    {
        return mk(ComputerSubsystem::Build, "Editing", "EDITING", "Smithy");
    }
    if leaf.contains("test") || matches!(leaf.as_str(), "run_tests" | "check" | "lint" | "fmt") {
        return mk(ComputerSubsystem::Build, "Testing", "TESTING", "Smithy");
    }
    if leaf.contains("build")
        || matches!(
            leaf.as_str(),
            "cargo" | "code_mode" | "proc_status" | "proc_stop" | "proc_list" | "tool_repair"
        )
    {
        return mk(ComputerSubsystem::Build, "Building", "BUILDING", "Smithy");
    }
    if leaf.contains("search")
        || leaf.contains("grep")
        || leaf.contains("find")
        || leaf.contains("symbol")
        || leaf.contains("definition")
        || leaf.starts_with("lsp_")
    {
        return mk(ComputerSubsystem::Read, "Searching", "SEARCHING", "Scriptorium");
    }
    if leaf.contains("read")
        || matches!(
            leaf.as_str(),
            "list_dir" | "outline" | "defs" | "self_map" | "hover" | "references" | "labyrinth"
        )
    {
        return mk(ComputerSubsystem::Read, "Reading", "READING", "Scriptorium");
    }
    if matches!(leaf.as_str(), "shell" | "exec" | "exec_command" | "proc_run") {
        if [
            "git push",
            "git fetch",
            "git pull",
            "git clone",
            "curl ",
            "wget ",
            "ssh ",
            "scp ",
            "gh ",
        ]
        .iter()
        .any(|v| args.contains(v))
        {
            return mk(ComputerSubsystem::Online, "Online", "ONLINE", "Gatehouse");
        }
        if ["git status", "git log", "git commit", "git add", "git diff"]
            .iter()
            .any(|v| args.contains(v))
        {
            return mk(ComputerSubsystem::Memory, "Git", "GIT", "Rookery");
        }
        if [
            "cargo test",
            "pytest",
            "npm test",
            "go test",
            "vitest",
            "jest",
        ]
        .iter()
        .any(|v| args.contains(v))
        {
            return mk(ComputerSubsystem::Build, "Testing", "TESTING", "Smithy");
        }
        if [
            "cargo", "rustc ", "make ", "ninja ", "cmake ", "gcc ", "clang ", "npm ", "pnpm ",
            "yarn ", "python", "node ", "tsc", "zig ",
        ]
        .iter()
        .any(|v| args.contains(v))
        {
            return mk(ComputerSubsystem::Build, "Building", "BUILDING", "Smithy");
        }
        if ["rg ", "grep ", "fd ", "find "]
            .iter()
            .any(|v| args.contains(v))
        {
            return mk(ComputerSubsystem::Read, "Searching", "SEARCHING", "Scriptorium");
        }
        return mk(ComputerSubsystem::Build, "Running", "SHELL", "Keep");
    }
    mk(ComputerSubsystem::Build, "Working", "ACTIVE", "Keep")
}

/// Build the 2-row "Model's Computer" live subsystem radar for the Agent Bay:
/// Row 1 lights up the active and recently touched subsystems (`READ · NET · BUILD · VIS · TEAM · MEM`).
/// Row 2 narrates the exact current computer action in plain English.
pub(crate) fn computer_radar_lines(
    state: PortraitState,
    active: Option<ComputerActivity>,
    touched_mask: u8,
    headline: &str,
    elapsed: Option<Duration>,
    turn_tool_count: usize,
    width: usize,
) -> [Line<'static>; 2] {
    let compact = width < 44;
    let sep = if compact { " " } else { "  " };
    let mut lamp_spans: Vec<Span<'static>> = Vec::with_capacity(ComputerSubsystem::ALL.len() * 3);
    for (i, sub) in ComputerSubsystem::ALL.iter().enumerate() {
        if i > 0 {
            lamp_spans.push(Span::raw(sep));
        }
        let is_active = active.is_some_and(|a| a.subsystem == *sub);
        let was_touched = (touched_mask & sub.bit()) != 0;
        let (dot, style) = if is_active {
            (
                "◉",
                Style::new().fg(sub.color()).add_modifier(Modifier::BOLD),
            )
        } else if was_touched {
            ("·", Style::new().fg(HUD_TEXT))
        } else {
            ("○", Style::new().fg(HUD_DIM))
        };
        lamp_spans.push(Span::styled(format!("{dot} {}", sub.tag()), style));
    }

    let (lead_glyph, lead_color, body_text) = match state {
        PortraitState::Blocked => (
            "▲ ",
            HUD_GOLD,
            "Action held · awaiting your approval".to_string(),
        ),
        PortraitState::Tool => {
            let color = active.map_or(HUD_BLUE, |a| a.subsystem.color());
            let landmark = active.map_or("Keep", |a| a.landmark);
            let age = elapsed
                .map(|d| format!(" · {:.1}s", d.as_secs_f32()))
                .unwrap_or_default();
            let detail = if headline.is_empty() {
                active.map_or("Running tool", |a| a.bay_verb).to_string()
            } else {
                headline.to_string()
            };
            ("▶ ", color, format!("{detail} · {landmark}{age}"))
        }
        PortraitState::Thinking => {
            let detail = if headline.is_empty() {
                "Reasoning · planning next action".to_string()
            } else {
                format!("Reasoning · last: {headline}")
            };
            ("◌ ", HUD_PHOSPHOR, detail)
        }
        PortraitState::Victory | PortraitState::Recovery => {
            let subs = touched_mask.count_ones();
            let summary = if turn_tool_count > 0 {
                format!("Settled · {turn_tool_count} tool(s) · {subs} subsystem(s)")
            } else {
                "Turn settled cleanly".to_string()
            };
            ("✓ ", HUD_VERIFIED, summary)
        }
        PortraitState::Idle => {
            if turn_tool_count > 0 {
                let subs = touched_mask.count_ones();
                (
                    "◇ ",
                    HUD_BLUE,
                    format!("Standing by · last turn: {turn_tool_count} tool(s) · {subs} subsys"),
                )
            } else {
                ("◇ ", HUD_DIM, "Standing by · ready for instructions".to_string())
            }
        }
    };

    let avail = width.saturating_sub(2);
    let clipped = if body_text.chars().count() > avail && avail > 1 {
        let mut s: String = body_text.chars().take(avail - 1).collect();
        s.push('…');
        s
    } else {
        body_text
    };
    let status_line = Line::from(vec![
        Span::styled(lead_glyph, Style::new().fg(lead_color).add_modifier(Modifier::BOLD)),
        Span::styled(
            clipped,
            if matches!(state, PortraitState::Blocked | PortraitState::Tool) {
                Style::new().fg(HUD_TEXT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(HUD_DIM)
            },
        ),
    ]);

    [Line::from(lamp_spans), status_line]
}

/// How long a Victory/Recovery marker keeps the portrait lit after a turn
/// settles. Expiry is age-based and pure: the render simply stops matching
/// once the marker is this old — nothing has to tick or clear it.
pub(crate) const PORTRAIT_MARKER_LIFETIME: Duration = Duration::from_secs(4);

/// Short-lived end-of-turn marker recorded by the App at the two settlement
/// sites where `world.turn_ended` fires. Derived from turn facts held on the
/// App (its own consecutive-failure count), never read back from world state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PortraitMarker {
    Victory,
    Recovery,
}

/// The six portrait states on the agent bay, in precedence order:
/// Blocked > Tool > Thinking > Victory/Recovery > Idle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PortraitState {
    /// A pending approval modal is waiting on the operator — the highest-value
    /// slice: a missed modal turns the portrait amber instead of idling mute.
    Blocked,
    /// A tool call is still running (unfinished strip entry).
    Tool,
    /// The model holds the flight slot and is producing.
    Thinking,
    /// The last turn settled clean.
    Victory,
    /// The last turn settled clean after >= 2 consecutive failures.
    Recovery,
    Idle,
}

impl PortraitState {
    /// The state word rendered beside the colored dot.
    pub(crate) fn word(self) -> &'static str {
        match self {
            PortraitState::Blocked => "blocked · awaiting approval",
            PortraitState::Tool => "tooling",
            PortraitState::Thinking => "thinking",
            PortraitState::Victory => "victory",
            PortraitState::Recovery => "recovered",
            PortraitState::Idle => "idle",
        }
    }

    /// Dot + border accent. Victory and Recovery share the alchemical green —
    /// the identity palette reserves HUD_VERIFIED for exactly "verified
    /// success and recovered state"; the word carries the distinction.
    pub(crate) fn color(self) -> Color {
        match self {
            PortraitState::Blocked => HUD_GOLD,
            PortraitState::Tool => HUD_BLUE,
            PortraitState::Thinking => HUD_PHOSPHOR,
            PortraitState::Victory | PortraitState::Recovery => HUD_VERIFIED,
            PortraitState::Idle => HUD_DIM,
        }
    }

    /// Border tint for the agent-bay frame; Idle keeps the default chrome.
    pub(crate) fn border_tint(self) -> Option<Color> {
        match self {
            PortraitState::Idle => None,
            state => Some(state.color()),
        }
    }
}

/// Pure precedence fold from already-sampled signals. The marker travels with
/// its age so expiry is decided here rather than at the sampling site: an
/// expired Victory/Recovery falls straight through to Idle.
pub(crate) fn portrait_state_from(
    blocked: bool,
    tool_running: bool,
    thinking: bool,
    marker: Option<(PortraitMarker, Duration)>,
) -> PortraitState {
    if blocked {
        return PortraitState::Blocked;
    }
    if tool_running {
        return PortraitState::Tool;
    }
    if thinking {
        return PortraitState::Thinking;
    }
    match marker {
        Some((PortraitMarker::Victory, age)) if age < PORTRAIT_MARKER_LIFETIME => {
            PortraitState::Victory
        }
        Some((PortraitMarker::Recovery, age)) if age < PORTRAIT_MARKER_LIFETIME => {
            PortraitState::Recovery
        }
        _ => PortraitState::Idle,
    }
}

/// The marker a settling turn leaves behind: ok after a failure run of >= 2 is
/// a Recovery, a plain ok is a Victory, a failed settlement leaves none.
/// `preceding_fail_run` is the App-side consecutive failed-settlement count
/// BEFORE this turn (turn facts, never world state).
pub(crate) fn turn_end_marker(ok: bool, preceding_fail_run: u32) -> Option<PortraitMarker> {
    if !ok {
        return None;
    }
    Some(if preceding_fail_run >= 2 {
        PortraitMarker::Recovery
    } else {
        PortraitMarker::Victory
    })
}

#[cfg(test)]
pub fn profile_lines(profile: AgentProfile, label: &str, active: bool) -> Vec<Line<'static>> {
    let status = if active { "active" } else { "idle" };
    vec![
        Line::from(vec![
            Span::styled("agent  ", Style::new().fg(HUD_BLUE)),
            Span::styled(
                profile.name,
                Style::new().fg(HUD_TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  label ", Style::new().fg(HUD_BLUE)),
            Span::raw(label.to_string()),
        ]),
        Line::from(vec![
            Span::styled("role   ", Style::new().fg(HUD_BLUE)),
            Span::raw(profile.role),
            Span::styled("  state ", Style::new().fg(HUD_BLUE)),
            Span::raw(status),
        ]),
        Line::from(vec![
            Span::styled("load   ", Style::new().fg(HUD_BLUE)),
            Span::raw(profile.detail),
        ]),
    ]
}

/// Legacy two-signal entry, kept as a wrapper over the stateful caption so
/// existing callers keep compiling: `active` maps onto the Thinking state.
pub fn compact_profile_lines<'a>(
    profile: AgentProfile,
    label: &'a str,
    active: bool,
) -> Vec<Line<'a>> {
    let state = if active {
        PortraitState::Thinking
    } else {
        PortraitState::Idle
    };
    compact_profile_lines_stateful(profile, label, state)
}

/// The compact bay caption with the six-state row: identity line unchanged,
/// the state row carries a colored dot + state word, detail stays dimmed.
/// Static styling per frame — nothing here animates. The route label is
/// borrowed; callers own any formatted preview string.
pub(crate) fn compact_profile_lines_stateful<'a>(
    profile: AgentProfile,
    label: &'a str,
    state: PortraitState,
) -> Vec<Line<'a>> {
    let mut identity = vec![Span::styled(
        profile.name,
        Style::new().fg(HUD_TEXT).add_modifier(Modifier::BOLD),
    )];
    // Skip box slugs that only repeat the portrait name (or are empty when
    // the box has no extra mode).
    if !label.is_empty() && !label.eq_ignore_ascii_case(profile.name) {
        identity.push(Span::styled(" · ", Style::new().fg(HUD_DIM)));
        identity.push(Span::raw(label));
    }
    // Aligned `key : value` rows (concept chrome: AGENT CORE identity table).
    let key = |name: &'static str| {
        vec![
            Span::styled(name, Style::new().fg(HUD_BLUE)),
            Span::styled(" : ", Style::new().fg(HUD_DIM)),
        ]
    };
    let mut agent_row = key("agent");
    agent_row.extend(identity);
    let mut state_row = key("state");
    state_row.extend([
        Span::styled("● ", Style::new().fg(state.color())),
        Span::styled(
            state.word(),
            Style::new().fg(state.color()).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::new().fg(HUD_DIM)),
        Span::styled(profile.role, Style::new().fg(HUD_BLUE)),
    ]);
    let mut info_row = key("route");
    info_row.push(Span::styled(profile.detail, Style::new().fg(HUD_DIM)));
    vec![
        Line::from(agent_row),
        Line::from(state_row),
        Line::from(info_row),
    ]
}

#[cfg(test)]
#[path = "../../../../tests/cockpit/app/agent_view__tests.rs"]
mod tests;
