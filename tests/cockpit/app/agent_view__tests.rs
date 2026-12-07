use super::*;
use crate::ui::agent_panel::profile::profile_for;

fn flatten(lines: &[Line<'_>]) -> String {
    lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn profile_lines_include_identity_and_role() {
    let profile = profile_for("codex");
    let text = flatten(&profile_lines(profile, "codex", false));
    assert!(text.contains("Codex"));
    assert!(text.contains("SOTA escalation"));
    assert!(text.contains("idle"));
    let compact = flatten(&compact_profile_lines(profile, "", false));
    assert!(compact.contains("Codex"));
    assert!(
        !compact.contains("codex"),
        "caption must not repeat the route slug: {compact}"
    );
}

#[test]
fn portrait_state_precedence_blocked_tool_thinking() {
    let fresh = Some((PortraitMarker::Victory, Duration::ZERO));
    assert_eq!(
        portrait_state_from(true, true, true, fresh),
        PortraitState::Blocked
    );
    assert_eq!(
        portrait_state_from(false, true, true, fresh),
        PortraitState::Tool
    );
    assert_eq!(
        portrait_state_from(false, false, true, fresh),
        PortraitState::Thinking
    );
    assert_eq!(
        portrait_state_from(false, false, false, None),
        PortraitState::Idle
    );
}

#[test]
fn portrait_marker_expires_and_recovery_needs_a_fail_run() {
    let fresh = PORTRAIT_MARKER_LIFETIME.saturating_sub(Duration::from_millis(1));
    assert_eq!(
        portrait_state_from(false, false, false, Some((PortraitMarker::Victory, fresh))),
        PortraitState::Victory
    );
    assert_eq!(
        portrait_state_from(false, false, false, Some((PortraitMarker::Recovery, fresh))),
        PortraitState::Recovery
    );
    assert_eq!(
        portrait_state_from(
            false,
            false,
            false,
            Some((PortraitMarker::Victory, PORTRAIT_MARKER_LIFETIME))
        ),
        PortraitState::Idle
    );
    assert_eq!(turn_end_marker(true, 0), Some(PortraitMarker::Victory));
    assert_eq!(turn_end_marker(true, 1), Some(PortraitMarker::Victory));
    assert_eq!(turn_end_marker(true, 2), Some(PortraitMarker::Recovery));
    assert_eq!(turn_end_marker(true, 7), Some(PortraitMarker::Recovery));
    assert_eq!(turn_end_marker(false, 5), None);
}

#[test]
fn stateful_caption_carries_dot_and_word() {
    let profile = profile_for("local");
    let lines = compact_profile_lines_stateful(profile, "local", PortraitState::Blocked);
    let text = flatten(&lines);
    assert!(text.contains("blocked · awaiting approval"), "got: {text}");
    assert!(text.contains("●"), "dot missing: {text}");
    let dot = &lines[1].spans[2];
    assert_eq!(dot.style.fg, Some(HUD_GOLD), "blocked dot must be amber");
    let text = flatten(&compact_profile_lines(profile, "local", true));
    assert!(text.contains("thinking"), "got: {text}");
    let text = flatten(&compact_profile_lines(profile, "local", false));
    assert!(text.contains("idle"), "got: {text}");
}

#[test]
fn compact_profile_lines_borrow_the_route_label() {
    let src = include_str!("../../../cockpit/src/ui/views/agent_view.rs");
    let start = src
        .find("pub(crate) fn compact_profile_lines_stateful")
        .expect("stateful caption");
    let body = src[start..].split("#[cfg(test)]").next().expect("body");
    assert!(
        !body.contains("to_string()"),
        "caption must borrow the route label: {body}"
    );
    assert!(
        body.contains("Span::raw(label)"),
        "caption must span the borrowed label: {body}"
    );
}

#[test]
fn computer_activity_classifier_maps_modern_tools_to_subsystems_and_landmarks() {
    let cases = [
        ("browser", "action=open, url=https://docs.rs", ComputerSubsystem::Online, "Browsing", "ONLINE", "Gatehouse"),
        ("web_fetch", "url=https://example.com", ComputerSubsystem::Online, "Online", "ONLINE", "Gatehouse"),
        ("desktop", "action=screenshot", ComputerSubsystem::Vision, "Desktop", "DESKTOP", "Observatory"),
        ("vision_look", "path=shot.png", ComputerSubsystem::Vision, "Vision", "VISION", "Observatory"),
        ("grep", "pattern=loop_card", ComputerSubsystem::Read, "Searching", "SEARCHING", "Scriptorium"),
        ("shell", "rg loop_card cockpit/src", ComputerSubsystem::Read, "Searching", "SEARCHING", "Scriptorium"),
        ("str_replace", "path=src/lib.rs", ComputerSubsystem::Build, "Editing", "EDITING", "Smithy"),
        ("shell", "cargo test --lib", ComputerSubsystem::Build, "Testing", "TESTING", "Smithy"),
        ("code_mode", "script=...", ComputerSubsystem::Build, "Building", "BUILDING", "Smithy"),
        ("consult_model", "question=review", ComputerSubsystem::Council, "Council", "COUNCIL", "Round Table"),
        ("memory_recall", "query=bench", ComputerSubsystem::Memory, "Memory", "MEMORY", "Chapel"),
        ("git_status", "", ComputerSubsystem::Memory, "Git", "GIT", "Rookery"),
    ];
    for (tool, args, sub, verb, badge, landmark) in cases {
        let act = classify_computer_activity(tool, args);
        assert_eq!(
            (act.subsystem, act.bay_verb, act.world_badge, act.landmark),
            (sub, verb, badge, landmark),
            "tool={tool} args={args}"
        );
    }
}

#[test]
fn computer_radar_lights_active_subsystem_and_explains_state() {
    let active = classify_computer_activity("browser", "action=open, url=https://docs.rs");
    let touched = ComputerSubsystem::Read.bit() | active.subsystem.bit();
    let lines = computer_radar_lines(
        PortraitState::Tool,
        Some(active),
        touched,
        "Browsing docs.rs",
        Some(Duration::from_millis(1200)),
        2,
        64,
    );
    let top = flatten(&lines[0..1]);
    let bot = flatten(&lines[1..2]);
    assert!(top.contains("◉ NET") && top.contains("· READ") && top.contains("○ BUILD"), "{top}");
    assert!(bot.contains("Browsing docs.rs") && bot.contains("Gatehouse") && bot.contains("1.2s"), "{bot}");

    let blocked = computer_radar_lines(PortraitState::Blocked, None, touched, "", None, 2, 64);
    assert!(flatten(&blocked[1..2]).contains("awaiting your approval"));

    let idle = computer_radar_lines(PortraitState::Idle, None, 0, "", None, 0, 64);
    assert!(flatten(&idle[1..2]).contains("ready for instructions"));
}
