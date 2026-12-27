use super::*;

#[test]
fn spawn_prompt_batches_only_tool_bearing_seats() {
    for grant in [Grant::None, Grant::ReadOnly, Grant::Code, Grant::Research] {
        let prompt = seat_system(
            "reviewer",
            "",
            Formation::Panel,
            2,
            grant,
            std::time::Duration::ZERO,
        );
        assert_eq!(prompt.contains("⠺⠉⠁"), grant != Grant::None);
        assert!(!prompt.contains("code_mode"));
    }
}

#[test]
fn spawn_code_grant_uses_coding_agent_prompt_not_consultation() {
    let code_prompt = seat_system(
        "seat-1",
        "",
        Formation::Solo,
        1,
        Grant::Code,
        std::time::Duration::ZERO,
    );
    assert!(
        code_prompt.starts_with(&super::book::ar_seats::CODING_AGENT.cells()),
        "tools=code seat should get CODING_AGENT prompt, got: {code_prompt}"
    );
    assert!(
        !code_prompt.contains(&super::book::ar_seats::SPAWN_SEAT.cells()),
        "tools=code seat must not receive consultation-only SPAWN_SEAT prompt: {code_prompt}"
    );
    for grant in [Grant::None, Grant::ReadOnly, Grant::Research] {
        let prompt = seat_system(
            "seat-1",
            "",
            Formation::Solo,
            1,
            grant,
            std::time::Duration::ZERO,
        );
        assert!(
            prompt.starts_with(&super::book::ar_seats::SPAWN_SEAT.cells()),
            "non-code grant {grant:?} should keep SPAWN_SEAT prompt: {prompt}"
        );
    }
}

#[test]
fn spawn_prompt_tells_seat_its_silence_clock_and_hard_cap() {
    let unbounded = seat_system(
        "seat-1",
        "",
        Formation::Panel,
        2,
        Grant::ReadOnly,
        std::time::Duration::ZERO,
    );
    assert!(!unbounded.contains("clock="), "{unbounded}");
    let bounded = seat_system(
        "seat-1",
        "",
        Formation::Panel,
        2,
        Grant::ReadOnly,
        std::time::Duration::from_secs(200),
    );
    assert!(
        bounded.contains("clock=200s of silence from your first response (hard cap 1000s)"),
        "{bounded}"
    );
}

#[test]
fn labyrinth_navigation_respects_scoped_workspace_read_grants() {
    let root = std::env::temp_dir().join(format!("angel-labyrinth-grants-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    crate::drive::labyrinth::initialize(&root).unwrap();
    crate::drive::labyrinth::observe_iteration(
        &root,
        "deli",
        "fixture",
        &["retained research lead".into()],
        &[],
    )
    .unwrap();
    let cargo = PinnedCargo::capture(&root);
    for grant in [Grant::None, Grant::ReadOnly, Grant::Code, Grant::Research] {
        let registry = grant.registry(&root, None, &cargo);
        assert_eq!(registry.has_tool("labyrinth"), grant != Grant::None);
        if grant != Grant::None {
            let reply = registry
                .dispatch("labyrinth", &serde_json::json!({"action":"plan"}))
                .unwrap();
            assert!(reply.contains("retained research lead"));
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
