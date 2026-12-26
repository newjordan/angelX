use super::*;
#[test]
fn spawn_default_is_unbounded_and_explicit_seconds_are_exact() {
    let _guard = crate::tests::env_lock();
    let _unset = crate::tests::TestEnvGuard::unset("ANGEL_SPAWN_TIMEOUT");
    let default = configured_formation_timeout(&serde_json::json!({}));
    assert!(
        default.is_zero(),
        "no clock cancels a seat unless one is set"
    );
    let _cap = crate::tests::TestEnvGuard::set("ANGEL_SPAWN_TIMEOUT", "7200");
    assert_eq!(
        configured_formation_timeout(&serde_json::json!({})).as_secs(),
        7200
    );
    assert_eq!(
        configured_formation_timeout(&serde_json::json!({"timeout_secs": 1})).as_secs(),
        1
    );
    assert!(configured_formation_timeout(&serde_json::json!({"timeout_secs": 0})).is_zero());
}

#[test]
fn seat_clock_waits_for_first_response_then_tracks_silence() {
    let started = Instant::now() - Duration::from_secs(300);
    let limit = Duration::from_secs(100);

    // No first response: the seat gets `limit` from spawn, and a cut
    // reports that failure with nothing to salvage.
    let mut silent = SeatProgress::default();
    assert_eq!(silent.expires_at(started, limit), started + limit);
    assert!(silent.salvage_answer(started, limit).is_none());
    assert!(
        silent
            .cut_reason(started, limit, "self")
            .contains("no first response"),
        "unresponsive seat must not read as salvaged work"
    );

    // Progress after the first response resets the silence clock: a seat
    // first heard from 290s ago but active 10s ago is not yet expired.
    let mut active = SeatProgress::default();
    active.observe(TurnEvent::Token("working".to_string()));
    active.first_response = Some(started + Duration::from_secs(10));
    active.last_progress = Some(Instant::now() - Duration::from_secs(10));
    assert!(
        active.expires_at(started, limit) > Instant::now(),
        "recent progress must extend the seat past first-response + limit"
    );
    assert!(
        active
            .cut_lead(started, limit)
            .is_some_and(|lead| lead.contains("made no progress")),
        "a silence cut must say so"
    );
}

#[test]
fn seat_clock_hard_cap_bounds_a_seat_that_keeps_making_progress() {
    let limit = Duration::from_secs(100);
    let first = Instant::now() - Duration::from_secs(1_000);
    let started = first - Duration::from_secs(5);
    let mut seat = SeatProgress::default();
    seat.observe(TurnEvent::Token("still going".to_string()));
    seat.first_response = Some(first);
    seat.last_progress = Some(Instant::now());
    assert_eq!(
        seat.expires_at(started, limit),
        first + limit * SEAT_TIMEOUT_HARD_MULTIPLIER,
        "progress may reset silence but never the hard cap"
    );
    assert!(
        seat.cut_lead(started, limit)
            .is_some_and(|lead| lead.contains("hard cap")),
        "a hard-cap cut must say so"
    );
}

#[test]
fn cut_seat_salvages_its_notes_and_tool_trail_as_an_answer() {
    let started = Instant::now();
    let limit = Duration::from_secs(100);
    let mut seat = SeatProgress::default();
    seat.observe(TurnEvent::Token(
        "found the stale route in transport".to_string(),
    ));
    seat.observe(TurnEvent::ToolCall {
        id: ToolEventId("t1".to_string()),
        name: "shell".to_string(),
        args_summary: "rg route src".to_string(),
    });
    let salvage = seat
        .salvage_answer(started, limit)
        .expect("seat with notes and tool work must salvage");
    assert!(salvage.contains("no final answer"), "{salvage}");
    assert!(
        salvage.contains("found the stale route in transport"),
        "{salvage}"
    );
    assert!(salvage.contains("shell(rg route src)"), "{salvage}");

    // A seat that only streamed a token and did no tool work still lands
    // its notes; a seat with neither notes nor tools does not.
    let mut notes_only = SeatProgress::default();
    notes_only.observe(TurnEvent::Token("reading the finish kernel".to_string()));
    assert!(notes_only.salvage_answer(started, limit).is_some());
    let mut empty = SeatProgress::default();
    empty.first_response = Some(started);
    empty.last_progress = Some(started);
    assert!(empty.salvage_answer(started, limit).is_none());
}

struct ParentCancelSeat {
    started: std::sync::mpsc::Sender<()>,
    observed: std::sync::mpsc::Sender<bool>,
    release: Arc<std::sync::atomic::AtomicBool>,
}

impl crate::agent::club::Club for ParentCancelSeat {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Err("unexpected non-streaming seat request".into())
    }

    fn label(&self) -> &str {
        "parent-cancel-seat"
    }

    fn chat_streaming(
        &self,
        _messages: &[crate::agent::club::ChatMsg],
        _tools: &[crate::agent::harness::ToolDef],
        cancel: &std::sync::atomic::AtomicBool,
        _on_delta: &mut dyn FnMut(crate::agent::club::StreamDelta),
    ) -> Result<crate::agent::club::ClubReply, String> {
        let _ = self.started.send(());
        while !cancel.load(std::sync::atomic::Ordering::Acquire)
            && !self.release.load(std::sync::atomic::Ordering::Acquire)
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let observed = cancel.load(std::sync::atomic::Ordering::Acquire);
        let _ = self.observed.send(observed);
        Err(if observed {
            "seat cancelled by formation".into()
        } else {
            "test fixture released after parent cancellation was not forwarded".into()
        })
    }
}

#[test]
fn parent_turn_cancellation_stops_formation_collector_and_cancels_seat() {
    let _guard = crate::tests::env_lock();
    let workspace =
        std::env::temp_dir().join(format!("angel_spawn_parent_cancel_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).unwrap();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (observed_tx, observed_rx) = std::sync::mpsc::channel();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let club: Arc<dyn crate::agent::club::Club> = Arc::new(ParentCancelSeat {
        started: started_tx,
        observed: observed_tx,
        release: Arc::clone(&release),
    });
    let tool = SpawnTool::new(workspace.clone(), Some(Arc::clone(&club)), vec![club]);
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = crate::agent::harness::Tool::call_with_cancel(
            &tool,
            &serde_json::json!({
                "task": "wait for parent cancellation",
                "formation": "solo",
                "n": 1,
                "timeout_secs": 0,
                "tools": "none"
            }),
            Some(&worker_cancel),
        );
        let _ = result_tx.send(result);
    });

    let started = started_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .is_ok();
    cancel.store(true, std::sync::atomic::Ordering::Release);
    let observed = match observed_rx.recv_timeout(std::time::Duration::from_secs(2)) {
        Ok(observed) => Some(observed),
        Err(_) => {
            release.store(true, std::sync::atomic::Ordering::Release);
            observed_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok()
        }
    };
    let result = match result_rx.recv_timeout(std::time::Duration::from_secs(2)) {
        Ok(result) => Some(result),
        Err(_) => {
            release.store(true, std::sync::atomic::Ordering::Release);
            result_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok()
        }
    };
    let worker_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !worker.is_finished() && std::time::Instant::now() < worker_deadline {
        std::thread::yield_now();
    }
    let worker_finished = worker.is_finished();
    if worker_finished {
        worker.join().unwrap();
    } else {
        drop(worker);
    }

    assert!(started, "formation did not start its seat");
    assert_eq!(observed, Some(true), "the existing seat token must be set");
    let returned_cancel_error = result.as_ref().is_some_and(|result| {
        result
            .as_ref()
            .err()
            .is_some_and(|error| error.contains("formation cancelled"))
    });
    assert!(
        returned_cancel_error,
        "parent cancellation should return the normal formation cancellation error: {result:?}"
    );
    assert!(worker_finished, "formation collector must stop promptly");
    let _ = std::fs::remove_dir_all(workspace);
}
