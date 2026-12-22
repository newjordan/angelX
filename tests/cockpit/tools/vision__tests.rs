use super::*;

#[test]
fn codex_vision_fallback_preserves_selection_and_requires_image_support() {
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!("angel-codex-vision-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let _home = TestEnvGuard::set("CODEX_HOME", root.to_str().unwrap());
    let _auth = TestEnvGuard::set(
        "ANGEL_OPENAI_AUTH_JSON",
        r#"{"tokens":{"access_token":"fixture-not-a-real-token"}}"#,
    );
    let _cleared: Vec<_> = [
        "ANGEL_VISION_URL",
        "ANGEL_VISION_MODEL",
        "ANGEL_VISION_CODEX_FALLBACK",
        "ANGEL_KIMI_URL",
        "ANGEL_KIMI_KEY",
        "ANGEL_OPENAI_MODEL",
        "ANGEL_OPENAI_REASONING_EFFORT",
        "ANGEL_REASONING_EFFORT",
    ]
    .into_iter()
    .map(TestEnvGuard::unset)
    .collect();
    std::fs::write(
        root.join("config.toml"),
        "model='fixture-vision'\nmodel_reasoning_effort='high'\n",
    )
    .unwrap();
    let catalog = |modalities: Vec<&str>| {
        serde_json::json!({"models": [{
            "slug": "fixture-vision", "display_name": "Fixture",
            "input_modalities": modalities,
            "supported_reasoning_levels": [{"effort": "high"}]
        }]})
        .to_string()
    };
    std::fs::write(
        root.join("models_cache.json"),
        catalog(vec!["text", "image"]),
    )
    .unwrap();
    // Without opt-in ANGEL_VISION_CODEX_FALLBACK=1, VisionBackend::new(run) fails closed
    // rather than silently billing the Codex subscription.
    assert!(!vision_backend_configured());
    assert!(
        resolve_vision_club()
            .err()
            .unwrap()
            .contains("ANGEL_VISION_CODEX_FALLBACK")
    );
    let _codex_fallback = TestEnvGuard::set("ANGEL_VISION_CODEX_FALLBACK", "1");
    let (_, selection, _) = codex_vision_config().unwrap();
    assert_eq!(
        (selection.model.as_str(), selection.effort.as_str()),
        ("fixture-vision", "high")
    );
    assert!(vision_backend_configured());
    let club = resolve_vision_club().unwrap();
    assert_eq!(club.label(), "codex-vision/fixture-vision");
    assert!(!club_is_text_only_for_vision(club.as_ref()));

    for modalities in [vec!["text"], vec![]] {
        std::fs::write(root.join("models_cache.json"), catalog(modalities)).unwrap();
        assert!(!vision_backend_configured());
        assert!(
            resolve_vision_club()
                .err()
                .unwrap()
                .contains("no cached image capability")
        );
    }
    std::fs::write(
        root.join("models_cache.json"),
        catalog(vec!["text", "image"]),
    )
    .unwrap();
    let _effort = TestEnvGuard::set("ANGEL_OPENAI_REASONING_EFFORT", "unsupported");
    assert!(!vision_backend_configured());
    assert!(
        resolve_vision_club()
            .err()
            .unwrap()
            .contains("not supported")
    );
    drop(_effort);
    let _no_auth = TestEnvGuard::set("ANGEL_OPENAI_AUTH_JSON", "{}");
    assert!(!vision_backend_configured());
    assert!(
        resolve_vision_club()
            .err()
            .unwrap()
            .contains("no signed-in Codex account")
    );

    let _kimi_url = TestEnvGuard::set("ANGEL_KIMI_URL", "http://127.0.0.1:9/v1");
    let _kimi_key = TestEnvGuard::set("ANGEL_KIMI_KEY", "fixture");
    let _kimi_model = TestEnvGuard::set("ANGEL_KIMI_MODEL", "k3-256k");
    assert!(!vision_backend_configured());
    assert!(
        resolve_vision_club()
            .err()
            .unwrap()
            .contains("no signed-in Codex account")
    );
    let _url = TestEnvGuard::set("ANGEL_VISION_URL", "http://127.0.0.1:9/v1");
    let _model = TestEnvGuard::set("ANGEL_VISION_MODEL", "explicit-vlm");
    assert_eq!(resolve_vision_club().unwrap().label(), "vision");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn image_cli_rejects_missing_or_extra_arguments_before_network() {
    for args in [
        vec![],
        vec!["image.png"],
        vec!["image.png", ""],
        vec!["image.png", "question", "extra"],
    ] {
        assert!(
            image_cli(args.into_iter().map(Into::into))
                .unwrap_err()
                .to_string()
                .contains("usage:")
        );
    }
}

#[cfg(unix)]
#[test]
fn duration_probe_hung_tree_is_bounded_even_under_yolo() {
    use std::os::unix::fs::PermissionsExt;

    let _guard = crate::tests::env_lock();
    let root = std::env::temp_dir().join(format!(
        "angel-vision-probe-hang-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ffprobe = bin.join("ffprobe");
    std::fs::write(&ffprobe, "#!/bin/sh\nsleep 30 &\nwait\n").unwrap();
    std::fs::set_permissions(&ffprobe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _path = crate::tests::TestEnvGuard::set("PATH", &path);
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "1");
    let started = std::time::Instant::now();

    assert_eq!(
        probe_duration_with_timeout(&root.join("clip.mp4"), Duration::from_millis(50)),
        None
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "hung ffprobe tree escaped its deadline: {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "subprocess fixture invoked by its parent test"]
fn duration_incomplete_pipe_fixture() {
    use crate::agent::service_process::tests::{
        FixtureCleanup, capture_evidence_fixture::EvidenceFixture,
    };
    let root = std::env::var_os("ANGEL_T_DURATION_EOF")
        .expect("subprocess fixture requires its parent test");
    let _cleanup = FixtureCleanup::new();
    for stream in ["stdout", "stderr"] {
        let mut fixture = EvidenceFixture::new(Path::new(&root), "duration", stream, "123.5\n");
        let result = probe_duration_command_with_timeout(fixture.command(), Duration::from_secs(5));
        fixture.finish();
        assert_eq!(
            result, None,
            "a numeric prefix needs complete output: {stream}"
        );
    }
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "printf '123.5\\n'"]);
    assert_eq!(
        probe_duration_command_with_timeout(command, Duration::from_secs(5)),
        Some(123.5)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn duration_rejects_numeric_prefix_with_missing_stdout_or_stderr_eof() {
    let filter = format!(
        "{}::duration_incomplete_pipe_fixture",
        module_path!().split_once("::").unwrap().1
    );
    crate::agent::service_process::tests::isolated_fixture(&filter, "ANGEL_T_DURATION_EOF");
}

#[test]
fn text_only_heuristic_covers_the_local_v4_serve_and_pro() {
    for label in [
        "deepseek-v4-flash-dspark",
        "deepseek-v4-flash",
        "deepseek-v4-pro",
        "deepseek-chat",
    ] {
        let club = LabelOnlyClub {
            label,
            modalities: vec![],
        };
        assert!(club_is_text_only_for_vision(&club), "{label}");
    }
}

#[test]
fn text_only_heuristic_never_claims_the_current_cloud_flash() {
    let club = LabelOnlyClub {
        label: "deepseek-flash",
        modalities: vec![],
    };
    assert!(!club_is_text_only_for_vision(&club));
}

#[test]
fn declared_metadata_outranks_the_name_heuristic_both_ways() {
    let declared_text = LabelOnlyClub {
        label: "deepseek-flash",
        modalities: vec!["text".into()],
    };
    assert!(
        club_is_text_only_for_vision(&declared_text),
        "a club that declares text-only is believed even when its name is multimodal"
    );
    let declared_image = LabelOnlyClub {
        label: "dsflash",
        modalities: vec!["text".into(), "image".into()],
    };
    assert!(
        !club_is_text_only_for_vision(&declared_image),
        "a club that declares image input is believed even when its name is text-only"
    );
}

#[test]
fn cloud_flash_keeps_image_bytes_native_and_never_dispatches_the_sidecar() {
    let _env = crate::tests::env_lock();
    let _vars = arm_vision_env();
    let vision = Arc::new(SidecarStub {
        chats: std::sync::atomic::AtomicUsize::new(0),
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    let club = HttpClub::new(
        "deepseek-flash",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        None,
    );
    assert_eq!(
        club.route_metadata().input_modalities,
        ["text", "image"],
        "the selected cloud Flash route declares native image input"
    );
    assert!(!club_is_text_only_for_vision(&club));
    assert!(vision_sidecar_prompt_hint(&club).is_none());

    let mut msg = ChatMsg::user_with_media("what is on screen?", vec![png_stub()]);
    assert!(!should_apply_vision_sidecar(&club, &msg));
    assert!(
        fold_vision_sidecar_into_convo(&club, std::slice::from_mut(&mut msg)).is_empty(),
        "no sidecar notice for a natively multimodal route"
    );
    assert!(
        msg.attachments
            .iter()
            .any(|media| matches!(media, Media::Image { b64, .. } if b64 == "AAAA")),
        "the encoded attachment bytes must reach the selected provider"
    );
    assert_eq!(&*msg.content, "what is on screen?");
    assert_eq!(
        DESCRIBE_MEDIA_CALLS.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the sidecar backend must not be called at all"
    );
    assert_eq!(vision.chats.load(std::sync::atomic::Ordering::SeqCst), 0);

    let _api_clubs = crate::tests::TestEnvGuard::set("ANGEL_API_CLUBS", "deepseek");
    let _key = crate::tests::TestEnvGuard::set("ANGEL_DEEPSEEK_KEY", "test-key");
    let _fwd = crate::tests::TestEnvGuard::set("ANGEL_DEEPSEEK_URL", "http://127.0.0.1:8799/v4");
    let _pin = crate::tests::TestEnvGuard::unset("ANGEL_DEEPSEEK_FLASH_MODEL");
    let (_, seat, _) = crate::agent::club::optional_sota_http_club(
        "deepseek-flash",
        "deepseek-flash",
        &["ANGEL_DEEPSEEK_URL"],
        "https://api.deepseek.com/v1",
        &["ANGEL_DEEPSEEK_FLASH_MODEL", "DEEPSEEK_FLASH_MODEL"],
        Some("deepseek-flash"),
        &["ANGEL_DEEPSEEK_KEY", "DEEPSEEK_API_KEY"],
    )
    .expect("configured DeepSeek Flash seat");
    assert_eq!(
        seat.route_metadata().input_modalities,
        ["text", "image"],
        "the configured route keeps the provider's capability behind a forwarder"
    );
    assert!(!club_is_text_only_for_vision(seat.as_ref()));
    let forwarded = ChatMsg::user_with_media("what is on screen?", vec![png_stub()]);
    assert!(!should_apply_vision_sidecar(seat.as_ref(), &forwarded));
    assert!(
        forwarded
            .attachments
            .iter()
            .any(|media| matches!(media, Media::Image { b64, .. } if b64 == "AAAA")),
        "the forwarder route must still carry the real image bytes"
    );
    assert_eq!(
        DESCRIBE_MEDIA_CALLS.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert_eq!(vision.chats.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn pro_and_local_dsflash_still_route_through_the_sidecar() {
    let _env = crate::tests::env_lock();
    let _vars = arm_vision_env();
    let vision = Arc::new(SidecarStub {
        chats: std::sync::atomic::AtomicUsize::new(0),
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    for (label, url, model) in [
        (
            "deepseek-v4-pro",
            "https://api.deepseek.com/v1",
            "deepseek-v4-pro",
        ),
        (
            "dsflash",
            "http://127.0.0.1:18888/v1",
            "deepseek-v4-flash-dspark",
        ),
        (
            "local-gateway",
            "http://127.0.0.1:18888/v1",
            "deepseek-v4-flash",
        ),
    ] {
        let club = HttpClub::new(label, url, model, None);
        assert!(
            club_is_text_only_for_vision(&club),
            "{label}/{model} stays text-only for vision"
        );
        let mut msg = ChatMsg::user_with_media("read this", vec![png_stub()]);
        assert!(should_apply_vision_sidecar(&club, &msg));
        let notices = fold_vision_sidecar_into_convo(&club, std::slice::from_mut(&mut msg));
        assert_eq!(notices.len(), 1, "{label}");
        assert!(
            msg.attachments.is_empty(),
            "{label}: the text-only hop must never see bare image parts"
        );
        assert!(msg.content.contains("a red square"), "{label}");
    }
    assert!(vision.chats.load(std::sync::atomic::Ordering::SeqCst) >= 3);
}

#[test]
fn resumed_image_history_keeps_book_and_recovery_metadata_through_both_rewrites() {
    let _env = crate::tests::env_lock();
    let _vars = arm_vision_env();
    let vision = Arc::new(SidecarStub {
        chats: std::sync::atomic::AtomicUsize::new(0),
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    let driver = HttpClub::new(
        "dsflash",
        "http://127.0.0.1:18888/v1",
        "deepseek-v4-flash",
        None,
    );
    let mut history = vec![ChatMsg::user_with_media("read this", vec![png_stub()])];
    let digest = "a".repeat(64);
    crate::agent::harness::book::continuity::bind_generation(&mut history, &digest).unwrap();
    history[0]
        .recovery_context
        .push(crate::agent::club::owned_recovery_context_ref());
    let saved = serde_json::to_vec(&history).unwrap();
    let restored: Vec<ChatMsg> = serde_json::from_slice(&saved).unwrap();
    let expected_recovery = restored[0].recovery_context.clone();

    let mut success = restored.clone();
    let notices = fold_vision_sidecar_into_convo(&driver, &mut success);
    assert_eq!(notices.len(), 1);
    assert!(success[0].content.contains("a red square"));
    assert!(success[0].attachments.is_empty());
    assert_eq!(
        crate::agent::harness::book::continuity::generation_digest(&success),
        Some(digest.as_str())
    );
    assert_eq!(success[0].recovery_context, expected_recovery);

    let mut failure = restored;
    drop_images_if_text_only(&driver, &mut failure[0]);
    assert!(failure[0].attachments.is_empty());
    assert_eq!(
        crate::agent::harness::book::continuity::generation_digest(&failure),
        Some(digest.as_str())
    );
    assert_eq!(failure[0].recovery_context, expected_recovery);
}

#[test]
fn image_capable_driver_looks_with_itself_and_kimi_is_not_a_vision_route() {
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let _cleared: Vec<_> = [
        "ANGEL_VISION_URL",
        "ANGEL_VISION_MODEL",
        "ANGEL_VISION_CODEX_FALLBACK",
        "ANGEL_VISION_NATIVE",
        "ANGEL_VISION_SIDECAR",
    ]
    .into_iter()
    .map(TestEnvGuard::unset)
    .collect();
    let _kimi_url = TestEnvGuard::set("ANGEL_KIMI_URL", "http://127.0.0.1:9/v1");
    let _kimi_key = TestEnvGuard::set("ANGEL_KIMI_KEY", "fixture");

    for (label, modalities) in [
        ("gpt-6.1-sol", vec!["text".into(), "image".into()]),
        ("gpt-6.1-terra", vec![]),
        ("claude-opus-5-5", vec![]),
        ("claude-sonnet-5-5", vec![]),
        ("grok-4.7", vec![]),
        ("gemini-4-neon", vec![]),
        ("kimi", vec!["text".into(), "image".into()]),
    ] {
        let club = Arc::new(LabelOnlyClub { label, modalities }) as Arc<dyn Club>;
        let backend = VisionBackend::for_driver(None, Some(&club));
        assert_eq!(backend.0.as_ref().unwrap().label(), label);
        assert!(
            vision_native_enabled(&backend),
            "{label} should default to native inline tool vision"
        );
    }

    let blind = Arc::new(LabelOnlyClub {
        label: "deepseek-v4-pro",
        modalities: vec!["text".into()],
    }) as Arc<dyn Club>;
    match VisionBackend::for_driver(None, Some(&blind)).0 {
        Err(error) => assert!(error.contains("no vision backend configured"), "{error}"),
        Ok(club) => panic!("text-only driver opened {}", club.label()),
    }

    let seeing = Arc::new(LabelOnlyClub {
        label: "gpt-6.1-sol",
        modalities: vec!["text".into(), "image".into()],
    }) as Arc<dyn Club>;
    let _url = TestEnvGuard::set("ANGEL_VISION_URL", "http://127.0.0.1:9/v1");
    let _model = TestEnvGuard::set("ANGEL_VISION_MODEL", "explicit-vlm");
    let explicit = VisionBackend::for_driver(None, Some(&seeing));
    assert_eq!(explicit.0.as_ref().unwrap().label(), "vision");
    assert!(!vision_native_enabled(&explicit));
}

#[test]
fn modalities_image_skips_text_only() {
    let club = LabelOnlyClub {
        label: "dsflash",
        modalities: vec!["text".into(), "image".into()],
    };
    assert!(!club_is_text_only_for_vision(&club));
}

#[test]
fn vision_capable_name_skips_sidecar() {
    let club = LabelOnlyClub {
        label: "qwen2.5-vl-7b",
        modalities: vec![],
    };
    assert!(!club_is_text_only_for_vision(&club));
}

#[test]
fn should_not_apply_without_images() {
    let club = LabelOnlyClub {
        label: "dsflash",
        modalities: vec![],
    };
    let msg = ChatMsg::user("hello");
    assert!(
        !msg.attachments
            .iter()
            .any(|m| matches!(m, Media::Image { .. }))
    );
    let _ = club;
    assert!(!should_apply_vision_sidecar(
        &LabelOnlyClub {
            label: "dsflash",
            modalities: vec![],
        },
        &ChatMsg::user("no media")
    ));
}

#[test]
fn rewrite_body_keeps_operator_question() {
    use crate::agent::harness::book::{d3_roles::pages, d456_knowledge::VISION};
    let body = sidecar_body(
        "vision",
        1,
        "A red button labeled Submit.",
        "what does the button say?",
    );
    assert!(body.contains("Submit"));
    assert!(body.contains("\n\n⠸⠙⠛ what does the button say?"), "{body}");
    assert!(!body.contains("Operator question"), "{body}");
    assert!(body.starts_with(&format!("{} vision · 1\n", pages(VISION, [5]))));
    assert!(!body.contains("[vision sidecar"));
    assert_eq!(sidecar_question(""), pages(VISION, [1, 2]));
    let asked = sidecar_question("what is this");
    assert!(asked.contains("\nwhat is this\n"), "{asked}");
    assert!(!asked.contains("Describe"), "{asked}");
}

#[test]
fn confined_path_rejects_escape() {
    let _guard = crate::tests::env_lock();
    let _yolo = crate::tests::TestEnvGuard::unset("ANGEL_YOLO");
    let ws = PathBuf::from("/tmp/ws");
    assert!(confined_path(&ws, "a/b.png").is_ok());
    assert!(confined_path(&ws, "../evil.png").is_err());
    assert!(confined_path(&ws, "/etc/passwd").is_err());
}

#[test]
fn confined_path_allows_external_paths_under_yolo() {
    let _guard = crate::tests::env_lock();
    let _yolo = crate::tests::TestEnvGuard::set("ANGEL_YOLO", "1");
    let ws = PathBuf::from("/app");
    assert_eq!(
        confined_path(&ws, "/tmp/frames/f000.png").unwrap(),
        PathBuf::from("/tmp/frames/f000.png")
    );
}

#[test]
fn glm_53_flash_declares_native_image_input_while_glm_53_stays_text_only() {
    let flash = HttpClub::new(
        "glm-5.3-flash",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        None,
    );
    assert_eq!(flash.route_metadata().input_modalities, ["text", "image"]);
    assert!(!club_is_text_only_for_vision(&flash));
    assert!(
        VisionBackend::for_driver(None, Some(&(Arc::new(flash) as Arc<dyn Club>))).configured()
    );

    let full = HttpClub::new(
        "glm-5.3",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3",
        None,
    );
    assert_eq!(full.route_metadata().input_modalities, ["text"]);
    assert!(club_is_text_only_for_vision(&full));
}

#[test]
fn kimi_k3_uses_itself_for_vision_under_yolo_when_image_capable() {
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let _cleared: Vec<_> = ["ANGEL_VISION_URL", "ANGEL_VISION_MODEL"]
        .into_iter()
        .map(TestEnvGuard::unset)
        .collect();
    let _yolo = TestEnvGuard::set("ANGEL_YOLO", "1");
    let kimi = Arc::new(HttpClub::new(
        "kimi-k3",
        "https://api.moonshot.ai/v1",
        "kimi-k3",
        None,
    )) as Arc<dyn Club>;
    assert_eq!(kimi.route_metadata().input_modalities, ["text", "image"]);
    assert!(!club_is_text_only_for_vision(kimi.as_ref()));
    assert_eq!(
        VisionBackend::for_driver(None, Some(&kimi))
            .0
            .unwrap()
            .label(),
        "kimi-k3"
    );
}

#[test]
fn describe_media_calls_vision_club_without_tools() {
    struct ToolCountClub {
        saw_tools: std::sync::atomic::AtomicUsize,
    }
    impl Club for ToolCountClub {
        fn respond(&self, _prompt: &str) -> Result<String, String> {
            Ok(String::new())
        }
        fn label(&self) -> &str {
            "tool-free-vision"
        }
        fn chat(&self, _messages: &[ChatMsg], tools: &[ToolDef]) -> Result<ClubReply, String> {
            self.saw_tools
                .store(tools.len(), std::sync::atomic::Ordering::SeqCst);
            Ok(ClubReply::Text("clean description".into()))
        }
    }
    let _env = crate::tests::env_lock();
    let club = Arc::new(ToolCountClub {
        saw_tools: std::sync::atomic::AtomicUsize::new(99),
    });
    let backend = VisionBackend(Ok(Arc::clone(&club) as Arc<dyn Club>), false);
    let (label, text) =
        describe_media_in(&backend, vec![png_stub()], "describe this frame").unwrap();
    assert_eq!(label, "tool-free-vision");
    assert_eq!(text, "clean description");
    assert_eq!(
        club.saw_tools.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "vision description must be a single tool-free chat call"
    );
}

struct TestVisionClubGuard;

impl TestVisionClubGuard {
    fn install(club: Arc<dyn Club>) -> Self {
        DESCRIBE_MEDIA_CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
        *test_vision_club_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(club);
        Self
    }
}

impl Drop for TestVisionClubGuard {
    fn drop(&mut self) {
        *test_vision_club_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        DESCRIBE_MEDIA_CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}

struct AgentTurnOnlyVisionClub {
    chats: std::sync::atomic::AtomicUsize,
    fail: bool,
}

struct SidecarStub {
    chats: std::sync::atomic::AtomicUsize,
}

impl Club for SidecarStub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn label(&self) -> &str {
        "vision-stub"
    }
    fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        self.chats.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(ClubReply::Text("a red square".to_string()))
    }
}

impl Club for AgentTurnOnlyVisionClub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn label(&self) -> &str {
        "vision-mock"
    }
    fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        let name = std::thread::current().name().unwrap_or("").to_string();
        assert_eq!(
            name, "agent-turn",
            "vision sidecar club.chat must run on agent-turn, not {name:?}"
        );
        self.chats.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.fail {
            Err("backend down".to_string())
        } else {
            Ok(ClubReply::Text("a red square".to_string()))
        }
    }
}

struct DsflashDriver {
    hops: std::sync::Mutex<Vec<String>>,
}

impl Club for DsflashDriver {
    fn respond(&self, prompt: &str) -> Result<String, String> {
        Ok(format!("dsflash: {prompt}"))
    }
    fn label(&self) -> &str {
        "dsflash"
    }
    fn route_metadata(&self) -> crate::agent::club::RouteMetadata {
        crate::agent::club::RouteMetadata {
            input_modalities: vec!["text".into()],
            ..Default::default()
        }
    }
    fn chat(&self, messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        let name = std::thread::current().name().unwrap_or("").to_string();
        if name != "agent-turn" {
            return Err(format!("driver chat on {name}, not agent-turn"));
        }
        let last = messages
            .iter()
            .rev()
            .find(|message| message.role == ChatRole::User)
            .ok_or_else(|| "no user message".to_string())?;
        if last
            .attachments
            .iter()
            .any(|media| matches!(media, Media::Image { .. }))
        {
            return Err("hop 1 raced vision sidecar: images still attached".into());
        }
        self.hops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(last.content.to_string());
        Ok(ClubReply::Text("ok from dsflash".into()))
    }
}

fn png_stub() -> Media {
    Media::Image {
        mime: "image/png".into(),
        b64: "AAAA".into(),
    }
}

fn arm_vision_env() -> (
    crate::tests::TestEnvGuard,
    crate::tests::TestEnvGuard,
    crate::tests::TestEnvGuard,
    crate::tests::TestEnvGuard,
) {
    (
        crate::tests::TestEnvGuard::set("ANGEL_LSP", "0"),
        crate::tests::TestEnvGuard::set("ANGEL_VISION_URL", "http://127.0.0.1:9/v1"),
        crate::tests::TestEnvGuard::set("ANGEL_VISION_MODEL", "mock-vlm"),
        crate::tests::TestEnvGuard::unset("ANGEL_VISION_SIDECAR"),
    )
}

fn park_turn(app: &mut crate::App, user_msg: ChatMsg) {
    let raw = Arc::clone(&user_msg.content);
    app.pending_turn = Some(crate::app::PendingTurn {
        raw: Arc::clone(&raw),
        user_msg,
        turn_evidence: None,
        echo_drawn: true,
        retry_draft: raw,
        clipboard_images: 0,
        launch: None,
    });
}

#[test]
fn launch_pending_turn_without_images_does_not_describe_media() {
    let _env = crate::tests::env_lock();
    let workspace = crate::tests::TestGitWorkspace::new(
        "launch_pending_turn_without_images_does_not_describe_media",
    );
    let _vars = arm_vision_env();
    let vision = Arc::new(AgentTurnOnlyVisionClub {
        chats: std::sync::atomic::AtomicUsize::new(0),
        fail: false,
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    let driver = Arc::new(DsflashDriver {
        hops: std::sync::Mutex::new(Vec::new()),
    });
    let mut app = crate::App::preview(crate::Viewer::static_preview());
    app.tools = Arc::new(workspace.registry());
    app.bag
        .replace_in_hand_club_for_test(Arc::clone(&driver) as Arc<dyn Club>);
    park_turn(&mut app, ChatMsg::user("no pictures, just text"));
    assert!(!should_apply_vision_sidecar(
        app.bag.in_hand().as_ref(),
        &ChatMsg::user("no pictures, just text")
    ));
    app.launch_pending_turn();
    assert_eq!(
        DESCRIBE_MEDIA_CALLS.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no-image launch must not call describe_media"
    );
    assert_eq!(vision.chats.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(
        !app.messages
            .iter()
            .any(|message| message.text.contains("describing")),
        "no-image fast path must not emit a describing line"
    );
    let thinking = app.thinking.take().expect("worker spawned");
    let result = thinking
        .rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("worker must finish without a vision hop");
    result.expect("text-only turn should succeed");
    assert_eq!(
        DESCRIBE_MEDIA_CALLS.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert_eq!(vision.chats.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn launch_pending_turn_rewrites_images_on_agent_turn_before_hop_1() {
    let _env = crate::tests::env_lock();
    let workspace = crate::tests::TestGitWorkspace::new(
        "launch_pending_turn_rewrites_images_on_agent_turn_before_hop_1",
    );
    let _vars = arm_vision_env();
    let vision = Arc::new(AgentTurnOnlyVisionClub {
        chats: std::sync::atomic::AtomicUsize::new(0),
        fail: false,
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    let driver = Arc::new(DsflashDriver {
        hops: std::sync::Mutex::new(Vec::new()),
    });
    let mut app = crate::App::preview(crate::Viewer::static_preview());
    app.tools = Arc::new(workspace.registry());
    app.bag
        .replace_in_hand_club_for_test(Arc::clone(&driver) as Arc<dyn Club>);
    let user_msg = ChatMsg::user_with_media("what is this", vec![png_stub()]);
    assert!(should_apply_vision_sidecar(
        app.bag.in_hand().as_ref(),
        &user_msg
    ));
    park_turn(&mut app, user_msg);
    app.launch_pending_turn();
    assert!(
        app.messages.iter().any(|message| {
            matches!(message.role, crate::ui::transcript::Role::System)
                && message.text.contains("describing")
        }),
        "UI may emit a describing line without waiting on the VLM"
    );
    let thinking = app.thinking.take().expect("worker spawned");
    let result = thinking
        .rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("worker must finish after off-thread sidecar rewrite");
    let (convo, answer, _, _) = result.expect("rewritten turn should reach hop 1");
    assert!(
        vision.chats.load(std::sync::atomic::Ordering::SeqCst) >= 1,
        "vision club.chat must run on agent-turn"
    );
    assert!(DESCRIBE_MEDIA_CALLS.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    assert!(
        convo.iter().all(|message| !message
            .attachments
            .iter()
            .any(|media| matches!(media, Media::Image { .. }))),
        "images must be rewritten before hop 1"
    );
    assert_eq!(answer, "ok from dsflash");
    let hop = driver
        .hops
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .last()
        .cloned()
        .unwrap_or_default();
    assert!(hop.contains("a red square"), "{hop}");
    assert!(hop.contains("⠸⠙⠛ what is this"), "{hop}");
}

#[test]
fn sidecar_failure_drops_images_for_text_only_clubs() {
    let _env = crate::tests::env_lock();
    let workspace =
        crate::tests::TestGitWorkspace::new("sidecar_failure_drops_images_for_text_only_clubs");
    let _vars = arm_vision_env();
    let vision = Arc::new(AgentTurnOnlyVisionClub {
        chats: std::sync::atomic::AtomicUsize::new(0),
        fail: true,
    });
    let _vision = TestVisionClubGuard::install(Arc::clone(&vision) as Arc<dyn Club>);
    let driver = Arc::new(DsflashDriver {
        hops: std::sync::Mutex::new(Vec::new()),
    });
    let mut app = crate::App::preview(crate::Viewer::static_preview());
    app.tools = Arc::new(workspace.registry());
    app.bag
        .replace_in_hand_club_for_test(Arc::clone(&driver) as Arc<dyn Club>);
    park_turn(
        &mut app,
        ChatMsg::user_with_media("inspect", vec![png_stub()]),
    );
    app.launch_pending_turn();
    let thinking = app.thinking.take().expect("worker spawned");
    let result = thinking
        .rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("failed sidecar must not hang hop 1");
    let (convo, answer, _, _) = result.expect("text-only drop still reaches hop 1");
    assert_eq!(answer, "ok from dsflash");
    let last_user = convo
        .iter()
        .rev()
        .find(|message| message.role == ChatRole::User)
        .expect("user turn");
    assert!(last_user.attachments.is_empty());
    assert!(
        last_user
            .content
            .contains(&crate::agent::harness::book::d3_roles::pages(
                crate::agent::harness::book::d456_knowledge::VISION,
                [6]
            )),
        "{}",
        last_user.content
    );
    let mut failed = false;
    while let Ok(event) = thinking.event_rx.try_recv() {
        if let crate::agent::harness::TurnEvent::Notice(note) = event
            && note.contains("vision sidecar failed")
        {
            failed = true;
        }
    }
    assert!(failed, "sidecar failure must still surface as a notice");
}

fn tiny_png_bytes() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn claude_grok_gemini_openai_and_kimi_k31_declare_native_image_input() {
    let cases = [
        (
            "claude-opus-5-5",
            "https://api.anthropic.com",
            "claude-opus-5-5",
        ),
        (
            "claude-sonnet-5-5",
            "https://api.anthropic.com",
            "claude-sonnet-5-5",
        ),
        ("grok-4.7", "https://api.x.ai/v1", "grok-4.7"),
        (
            "gemini-4-neon",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-4-neon",
        ),
        ("k3.1-pro", "https://api.kimi.ai/coding/v1", "k3.1-pro"),
        ("gpt-6-sol", "https://api.openai.com/v1", "gpt-6-sol"),
    ];
    for (label, url, model) in cases {
        let club = HttpClub::new(label, url, model, None);
        assert_eq!(
            club.route_metadata().input_modalities,
            ["text", "image"],
            "{label} on {url} must declare text+image"
        );
        assert!(club_can_read_images(&club), "{label}");
        assert!(!club_is_text_only_for_vision(&club), "{label}");
    }
    let local_blind = HttpClub::new(
        "local-serve",
        "http://127.0.0.1:8000/v1",
        "deepseek-v4-flash-dspark",
        None,
    );
    assert!(local_blind.route_metadata().input_modalities.is_empty());
    assert!(club_is_text_only_for_vision(&local_blind));
    assert!(!club_can_read_images(&local_blind));
}

#[test]
fn vision_look_and_video_look_attach_natively_by_default_and_respect_opt_out() {
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let _cleared: Vec<_> = [
        "ANGEL_VISION_URL",
        "ANGEL_VISION_MODEL",
        "ANGEL_VISION_NATIVE",
        "ANGEL_VISION_SIDECAR",
        "ANGEL_VISION_CODEX_FALLBACK",
    ]
    .into_iter()
    .map(TestEnvGuard::unset)
    .collect();
    let root = std::env::temp_dir().join(format!(
        "angel-native-vision-default-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let img_a = root.join("frame_a.png");
    let img_b = root.join("frame_b.png");
    std::fs::write(&img_a, tiny_png_bytes()).unwrap();
    std::fs::write(&img_b, tiny_png_bytes()).unwrap();

    struct CountingSeeingClub {
        chats: std::sync::atomic::AtomicUsize,
    }
    impl Club for CountingSeeingClub {
        fn respond(&self, _prompt: &str) -> Result<String, String> {
            Ok(String::new())
        }
        fn label(&self) -> &str {
            "claude-opus-5-5"
        }
        fn route_metadata(&self) -> crate::agent::club::RouteMetadata {
            crate::agent::club::RouteMetadata {
                input_modalities: vec!["text".into(), "image".into()],
                ..Default::default()
            }
        }
        fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
            self.chats.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ClubReply::Text("sidecar read".into()))
        }
    }

    let driver = Arc::new(CountingSeeingClub {
        chats: std::sync::atomic::AtomicUsize::new(0),
    });
    let club: Arc<dyn Club> = Arc::clone(&driver) as Arc<dyn Club>;
    let registry = crate::agent::harness::ToolRegistry::with_team_self_in_run(
        root.clone(),
        vec![Arc::clone(&club)],
        Some(Arc::clone(&club)),
        None,
    );

    // Default native-first with SmartCell v5.6: multi-image look packs into a SmartCell contact sheet,
    // while raw_frames=true attaches every frame separately without an out-of-band chat call.
    let sc_raw = registry
        .dispatch(
            "vision_look",
            &serde_json::json!({
                "paths": ["frame_a.png", "frame_b.png"],
                "question": "compare both frames"
            }),
        )
        .unwrap();
    let (sc_text, sc_media) = take_native_tool_media(sc_raw);
    assert!(
        sc_text.contains("[vision_look · 1 image(s) attached natively]"),
        "{sc_text}"
    );
    assert_eq!(sc_media.len(), 1);

    let v_raw = registry
        .dispatch(
            "vision_look",
            &serde_json::json!({
                "paths": ["frame_a.png", "frame_b.png"],
                "raw_frames": true,
                "question": "compare both frames"
            }),
        )
        .unwrap();
    let (v_text, v_media) = take_native_tool_media(v_raw);
    assert!(
        v_text.contains("[vision_look · 2 image(s) attached natively]"),
        "{v_text}"
    );
    assert_eq!(v_media.len(), 2);

    // Calling video_look on a freshly viewed frame triggers SmartCell linked-cell dedup;
    // passing raw_frames=true (or resetting ledger) attaches the image natively.
    crate::agent::tools::vision::smartcell::reset_session_ledger();
    let vid_raw = registry
        .dispatch(
            "video_look",
            &serde_json::json!({
                "path": "frame_a.png",
                "question": "check continuity"
            }),
        )
        .unwrap();
    let (vid_text, vid_media) = take_native_tool_media(vid_raw);
    assert!(
        vid_text.contains("[video_look · 1 image(s) attached natively]"),
        "{vid_text}"
    );
    assert_eq!(vid_media.len(), 1);
    assert_eq!(
        driver.chats.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "native mode must not burn an out-of-band sidecar API call"
    );

    // Explicit opt-out ANGEL_VISION_NATIVE=0 uses the active driver in a single-shot call.
    let _opt_out = TestEnvGuard::set("ANGEL_VISION_NATIVE", "0");
    let sidecar_raw = registry
        .dispatch(
            "vision_look",
            &serde_json::json!({
                "path": "frame_a.png",
                "question": "describe it"
            }),
        )
        .unwrap();
    let (s_text, s_media) = take_native_tool_media(sidecar_raw);
    assert!(s_media.is_empty());
    assert!(
        s_text.contains("[vision_look via claude-opus-5-5 · 1 frame(s)]"),
        "{s_text}"
    );
    assert!(s_text.contains("sidecar read"), "{s_text}");
    assert_eq!(driver.chats.load(std::sync::atomic::Ordering::SeqCst), 1);

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn dynamic_driver_switch_updates_vision_backend_and_advertised_tool() {
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let _cleared: Vec<_> = [
        "ANGEL_VISION_URL",
        "ANGEL_VISION_MODEL",
        "ANGEL_VISION_NATIVE",
        "ANGEL_VISION_SIDECAR",
        "ANGEL_VISION_CODEX_FALLBACK",
    ]
    .into_iter()
    .map(TestEnvGuard::unset)
    .collect();
    let root = std::env::temp_dir().join(format!(
        "angel-dynamic-vision-switch-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("shot.png"), tiny_png_bytes()).unwrap();

    let blind = Arc::new(LabelOnlyClub {
        label: "deepseek-v4-pro",
        modalities: vec!["text".into()],
    }) as Arc<dyn Club>;
    let kimi = Arc::new(LabelOnlyClub {
        label: "kimi-k3",
        modalities: vec!["text".into(), "image".into()],
    }) as Arc<dyn Club>;
    let claude = Arc::new(LabelOnlyClub {
        label: "claude-opus-5-5",
        modalities: vec!["text".into(), "image".into()],
    }) as Arc<dyn Club>;

    let registry = crate::agent::harness::ToolRegistry::with_team_self_in_run(
        root.clone(),
        vec![Arc::clone(&blind), Arc::clone(&kimi), Arc::clone(&claude)],
        Some(Arc::clone(&blind)),
        None,
    );
    assert!(!registry.current_vision().configured());
    assert!(
        !registry
            .defs_for_run(None, false)
            .iter()
            .any(|d| d.name == "vision_look"),
        "vision_look must stay hidden while active driver is text-only without an explicit sidecar"
    );
    let err = registry
        .dispatch(
            "video_look",
            &serde_json::json!({"path": "shot.png", "question": "inspect"}),
        )
        .unwrap_err();
    assert!(err.contains("no vision backend configured"), "{err}");

    // Switch to Kimi: Kimi uses itself when explicitly selected.
    registry.sync_vision_for_driver(&kimi);
    assert!(registry.current_vision().configured());
    assert!(Arc::ptr_eq(
        registry.current_vision().0.as_ref().unwrap(),
        &kimi
    ));
    assert!(
        registry
            .defs_for_run(None, false)
            .iter()
            .any(|d| d.name == "vision_look")
    );

    // Switch to Claude: vision immediately follows Claude and never stays pinned to Kimi.
    registry.sync_vision_for_driver(&claude);
    assert!(Arc::ptr_eq(
        registry.current_vision().0.as_ref().unwrap(),
        &claude
    ));
    let out = registry
        .dispatch(
            "vision_look",
            &serde_json::json!({"path": "shot.png", "question": "inspect"}),
        )
        .unwrap();
    let (body, media) = take_native_tool_media(out);
    assert!(body.contains("attached natively"), "{body}");
    assert_eq!(media.len(), 1);

    // Switch back to text-only: fails closed again.
    registry.sync_vision_for_driver(&blind);
    assert!(!registry.current_vision().configured());
    assert!(
        !registry
            .defs_for_run(None, false)
            .iter()
            .any(|d| d.name == "vision_look")
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn qwen4_models_are_recognized_as_native_vision_drivers() {
    let qwen4 = HttpClub::new(
        "local",
        "http://192.168.1.144:8004/v1",
        "Qwen4-35B-A3B",
        None,
    );
    assert!(club_can_read_images(&qwen4));
    assert!(!club_is_text_only_for_vision(&qwen4));

    let qwen4_org = HttpClub::new(
        "local",
        "http://192.168.1.144:8004/v1",
        "Qwen/Qwen4-35B-A3B",
        None,
    );
    assert!(club_can_read_images(&qwen4_org));

    let qwen3_4b = HttpClub::new("local", "http://127.0.0.1:8004/v1", "Qwen3-4B", None);
    assert!(!club_can_read_images(&qwen3_4b));
}
