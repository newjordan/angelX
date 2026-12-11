use super::*;

#[test]
fn failure_backoff_arms_and_escalates() {
    let _guard = crate::tests::env_lock();
    let mut state = BgCompactState::default();
    let now = Instant::now();
    assert!(!state.cooling_down(now), "fresh state has no cooldown");
    let first = state.note_failure(now);
    assert_eq!(first, Duration::from_secs(120), "default base cooldown");
    assert!(state.cooling_down(now), "failure arms the cooldown");
    assert!(
        !state.cooling_down(now + first),
        "cooldown expires exactly at the boundary"
    );
    state.note_failure(now);
    let third = state.note_failure(now);
    assert_eq!(
        third,
        Duration::from_secs(600),
        "three consecutive failures escalate to 5x base"
    );
    state.note_success();
    assert!(!state.cooling_down(now), "success clears the backoff");
    assert_eq!(
        state.note_failure(now),
        Duration::from_secs(120),
        "success also resets the escalation counter"
    );
}

#[test]
fn compact_url_label_matches_http_club_name_and_arms_cooldown() {
    let _guard = crate::tests::env_lock();
    assert!(is_compact_url_label("compact"));
    assert!(is_compact_url_label("compact/treebeard"));
    assert!(!is_compact_url_label("openai/gpt-6.2-sol"));

    note_compact_url_success();
    assert!(!compact_url_in_cooldown());

    let club = crate::agent::club::HttpClub::new(
        "compact",
        "http://127.0.0.1:1",
        "treebeard",
        None,
    );
    assert!(
        is_compact_url_label(club.label()),
        "HttpClub('compact') label {:?} must trip the ANGEL_COMPACT_URL circuit breaker",
        club.label()
    );
    note_compact_url_failure();
    assert!(compact_url_in_cooldown());
    note_compact_url_success();
    assert!(!compact_url_in_cooldown());
}
