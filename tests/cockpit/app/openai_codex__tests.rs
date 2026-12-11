use super::*;

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    crate::tests::env_lock()
}

const PREFIX_ENV: &[&str] = &[
    "ANGEL_REASONING_EFFORT",
    "ANGEL_DEEPSEEK_REASONING_EFFORT",
    "ANGEL_ANTHROPIC_EFFORT",
    "ANGEL_PREFIX_OPENAI_REASONING_EFFORT",
    "ANGEL_PREFIX_GROK_REASONING_EFFORT",
    "ANGEL_PREFIX_DEEPSEEK_REASONING_EFFORT",
    "ANGEL_PREFIX_DEEPSEEK_FORWARDER_REASONING_EFFORT",
    "ANGEL_PREFIX_QWEN_REASONING_EFFORT",
    "ANGEL_PREFIX_GLM_REASONING_EFFORT",
    "ANGEL_ANTHROPIC_REASONING_EFFORT",
    "ANGEL_OPENROUTER_REASONING_EFFORT",
    "ANGEL_PREFIX_OPENAI_REASONING_DIALECT",
    "ANGEL_PREFIX_GROK_REASONING_DIALECT",
    "ANGEL_PREFIX_DEEPSEEK_REASONING_DIALECT",
    "ANGEL_PREFIX_DEEPSEEK_FORWARDER_REASONING_DIALECT",
    "ANGEL_PREFIX_QWEN_REASONING_DIALECT",
    "ANGEL_PREFIX_GLM_REASONING_DIALECT",
    "ANGEL_ANTHROPIC_REASONING_DIALECT",
    "ANGEL_OPENROUTER_REASONING_DIALECT",
    "ANGEL_SOTA_CAVEMAN",
    "ANGEL_ECON",
    "ANGEL_BOOK_INTRO",
    "ANGEL_OPT_DUP",
    "ANGEL_OPENROUTER_ANTHROPIC_CACHE",
    "ANGEL_ANTHROPIC_CACHE_PREFIX_FLOOR",
    "ANGEL_ANTHROPIC_CACHE_TTL",
    "ANGEL_OPENAI_REPLAY",
    "ANGEL_OPENAI_SESSION_ID",
    "ANGEL_OPENAI_REASONING_EFFORT",
    "ANGEL_META_REPLAY",
    "ANGEL_META_API",
    "ANGEL_META_REASONING_EFFORT",
    "ANGEL_META_REASONING_SUMMARY",
    "ANGEL_PXPIPE",
    "ANGEL_PXPIPE_REQUIRED",
    "ANGEL_SEAT_PROFILE",
];

struct PrefixEnv {
    previous: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl PrefixEnv {
    fn scrub(keys: &[&'static str]) -> Self {
        let mut previous = Vec::with_capacity(keys.len());
        for &key in keys {
            previous.push((key, std::env::var_os(key)));
            unsafe { std::env::remove_var(key) };
        }
        resync_prefix_env();
        Self { previous }
    }
}

impl Drop for PrefixEnv {
    fn drop(&mut self) {
        for (key, value) in self.previous.drain(..).rev() {
            match value {
                Some(value) => unsafe { std::env::set_var(key, value) },
                None => unsafe { std::env::remove_var(key) },
            }
        }
        resync_prefix_env();
    }
}

fn resync_prefix_env() {
    crate::agent::club::resync_reasoning_effort_env_from_env();
    crate::agent::club::resync_prompt_cache_from_env();
    crate::agent::club::resync_openrouter_anthropic_cache_from_env();
}

fn fake_jwt(payload: serde_json::Value) -> String {
    let p = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&payload).unwrap());
    format!("aaa.{p}.bbb")
}

#[test]
fn jwt_exp_and_account_id_decode() {
    let exp = now_secs() + 3600;
    let tok = fake_jwt(serde_json::json!({
        "exp": exp,
        "https://api.openai.com/auth": { "chatgpt_account_id": "acct_123" }
    }));
    assert_eq!(jwt_exp(&tok), Some(exp));
    assert_eq!(account_id_from_jwt(&tok).as_deref(), Some("acct_123"));
    assert_eq!(jwt_exp("not.a.jwt"), None);
}

#[test]
fn load_parses_chatgpt_auth_and_falls_back_to_id_token_account() {
    let id = fake_jwt(serde_json::json!({
        "https://api.openai.com/auth": { "chatgpt_account_id": "acct_from_id" }
    }));
    let v = serde_json::json!({
        "auth_mode": "chatgpt",
        "tokens": { "id_token": id, "access_token": "AT", "refresh_token": "RT", "account_id": "" },
        "last_refresh": "2026-06-17T19:34:00Z",
    });
    let auth = ChatGptAuth::from_value(&v, PathBuf::from("/tmp/x")).expect("loads");
    assert_eq!(auth.access_token, "AT");
    assert_eq!(auth.refresh_token, "RT");
    assert_eq!(auth.account_id, "acct_from_id");
}

#[test]
fn load_rejects_missing_or_empty_token() {
    assert!(ChatGptAuth::from_value(&serde_json::json!({}), PathBuf::from("/x")).is_none());
    let v = serde_json::json!({ "tokens": { "access_token": "" } });
    assert!(ChatGptAuth::from_value(&v, PathBuf::from("/x")).is_none());
}

#[test]
fn minimal_in_memory_auth_snapshot_loads_without_a_disk_path() {
    let raw = serde_json::json!({
        "tokens": {
            "access_token": "AT",
            "refresh_token": "RT",
            "account_id": "acct"
        }
    })
    .to_string();
    let auth = ChatGptAuth::from_json(&raw, PathBuf::new()).expect("loads");
    assert_eq!(auth.access_token, "AT");
    assert_eq!(auth.refresh_token, "RT");
    assert_eq!(auth.account_id, "acct");
    assert!(auth.path.as_os_str().is_empty());
}

#[test]
fn expired_when_exp_past_or_unreadable() {
    let stale = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() - 10 })),
        refresh_token: "RT".into(),
        account_id: "a".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    assert!(stale.is_expired());
    let fresh = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 })),
        ..stale.clone()
    };
    assert!(!fresh.is_expired());
    let opaque = ChatGptAuth {
        access_token: "opaque".into(),
        ..stale
    };
    assert!(
        opaque.is_expired(),
        "an unreadable token is treated as expired"
    );
}

pub(super) fn club() -> CodexClub {
    club_for("test-openai-model")
}

fn club_for(model: &str) -> CodexClub {
    let auth = ChatGptAuth {
        access_token: "AT".into(),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    CodexClub::new("openai", model, auth)
}

#[test]
fn responses_request_preserves_optional_shell_scope() {
    use crate::agent::harness::Tool;

    let shell = crate::agent::tools::shell::ShellTool::in_dir(PathBuf::from("/workspace"));
    let definition = shell.def();
    let original = definition.params.clone();
    let body = club().build_request(&[ChatMsg::user("inspect")], &[definition]);
    let tool = &body["tools"][0];
    assert_eq!(tool["name"], "shell");
    assert_eq!(tool["strict"], false);
    assert_eq!(tool["parameters"], original);
    assert_eq!(
        tool["parameters"]["required"],
        serde_json::json!(["command"])
    );
    assert!(
        tool["parameters"]["properties"]
            .get("write_paths")
            .is_none()
    );
}

fn reasoning_club() -> CodexClub {
    let auth = ChatGptAuth {
        access_token: "AT".into(),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    CodexClub::new_with_reasoning(
        "openai",
        "gpt-test",
        auth,
        Some("high".into()),
        vec!["low".into(), "medium".into(), "high".into()],
    )
}

#[test]
fn openai_codex_resolved_selection_reaches_responses_fixture() {
    let _guard = env_lock();
    use crate::tests::TestEnvGuard;
    let dir = std::env::temp_dir().join(format!("codex-selection-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        "model='gpt-6-astra'\nmodel_reasoning_effort='medium'\n",
    )
    .unwrap();
    std::fs::write(dir.join("models_cache.json"), serde_json::json!({"models":[
            {"slug":"gpt-5.6-luna","display_name":"Luna","supported_reasoning_levels":[{"effort":"max"}]},
            {"slug":"gpt-6-astra","display_name":"Astra","supported_reasoning_levels":[{"effort":"medium"}]}
        ]}).to_string()).unwrap();
    let _codex_home = TestEnvGuard::set("CODEX_HOME", dir.to_str().unwrap());
    let _driver = TestEnvGuard::unset("ANGEL_DRIVER");
    let _global = TestEnvGuard::unset("ANGEL_REASONING_EFFORT");
    for (pins, model, effort, source) in [
        (true, "gpt-5.6-luna", "max", "env"),
        (false, "gpt-6-astra", "medium", "codex-config"),
    ] {
        let _model = if pins {
            TestEnvGuard::set("ANGEL_OPENAI_MODEL", model)
        } else {
            TestEnvGuard::unset("ANGEL_OPENAI_MODEL")
        };
        let _effort = if pins {
            TestEnvGuard::set("ANGEL_OPENAI_REASONING_EFFORT", effort)
        } else {
            TestEnvGuard::unset("ANGEL_OPENAI_REASONING_EFFORT")
        };
        let selection = CodexClub::resolve_selection();
        assert!(selection.error.is_none(), "{:?}", selection.error);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let request = read_http_request(&mut sock);
            let body: serde_json::Value =
                serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n").unwrap();
            body
        });
        let auth = ChatGptAuth {
            access_token: fake_jwt(serde_json::json!({"exp":now_secs()+3600})),
            refresh_token: "fixture".into(),
            account_id: "fixture".into(),
            path: dir.join("unused-auth.json"),
            disk_snapshot: None,
        };
        let mut club = CodexClub::new_with_reasoning(
            "openai",
            model,
            auth,
            Some(effort.into()),
            vec![effort.into()],
        )
        .with_selection(selection);
        club.responses_url_override = Some(format!("http://{addr}"));
        let defaults = club.resolved_model_defaults();
        assert_eq!(defaults["model_source"], source);
        assert_eq!(defaults["reasoning_effort_source"], source);
        assert_eq!(club.respond("fixture").unwrap(), "ok");
        let wire = server.join().unwrap();
        assert_eq!(wire["model"], model);
        assert_eq!(wire["model"], defaults["model"]);
        assert_eq!(wire["reasoning"]["effort"], effort);
        assert_eq!(wire["reasoning"]["effort"], defaults["reasoning_effort"]);
        assert_eq!(wire["reasoning"]["summary"], "auto");
    }
    let _model = TestEnvGuard::set("ANGEL_OPENAI_MODEL", "gpt-5.6-luna");
    let _effort = TestEnvGuard::set("ANGEL_OPENAI_REASONING_EFFORT", "invented");
    let club = club().with_selection(CodexClub::resolve_selection());
    let error = club.respond("fixture").unwrap_err();
    assert!(error.contains("supported efforts: [max]"), "{error}");
    assert_eq!(
        club.resolved_model_defaults()["reasoning_effort"],
        "invented"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn codex_config_reads_model_and_reasoning_effort() {
    let config = config_from_str(
        r#"
model = "gpt-5.6-sol"
model_reasoning_effort = "ultra"
"#,
    )
    .unwrap();
    assert_eq!(config.model.as_deref(), Some("gpt-5.6-sol"));
    assert_eq!(config.model_reasoning_effort.as_deref(), Some("ultra"));
}

#[test]
fn model_catalog_is_visible_sorted_and_carries_exact_efforts() {
    let models = model_catalog_from_str(
        r#"{
  "models": [
    {"slug":"hidden","display_name":"Hidden","visibility":"hide","priority":0},
    {"slug":"terra","display_name":"Terra","visibility":"list","priority":2,
     "default_reasoning_level":"medium","supported_reasoning_levels":[{"effort":"low","description":"fast"},{"effort":"medium","description":"balanced"}]},
    {"slug":"sol","display_name":"Sol","visibility":"list","priority":1,
     "description":"  Frontier\n agentic coding model.  ","context_window":372000,
     "input_modalities":["text","image"],"additional_speed_tiers":["fast"],
     "default_reasoning_level":"ultra","supported_reasoning_levels":[{"effort":"high","description":"deep"},{"effort":"ultra","description":"deepest"}]}
  ]
}"#,
    );
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].slug, "sol");
    assert_eq!(models[0].default_reasoning_level, "ultra");
    assert_eq!(models[0].supported_reasoning_levels[1].effort, "ultra");
    let metadata = models[0].route_metadata();
    assert_eq!(
        metadata.description.as_deref(),
        Some("Frontier agentic coding model.")
    );
    assert_eq!(metadata.context_window, Some(372_000));
    assert_eq!(metadata.input_modalities, ["text", "image"]);
    assert_eq!(metadata.speed_tiers, ["fast"]);
    assert_eq!(metadata.reasoning_description("ULTRA"), Some("deepest"));
    assert_eq!(models[1].slug, "terra");
}

#[test]
fn reasoning_effort_is_backend_owned_and_selects_only_supported_levels() {
    let club = reasoning_club();
    let body = club.build_request(&[ChatMsg::user("hi")], &[]);
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(
        body["reasoning"]["summary"], "auto",
        "hosted models expose only summaries — dropping them blanks the thinking panel"
    );
    assert_eq!(club.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(club.set_reasoning_effort("low").as_deref(), Some("low"));
    assert_eq!(club.set_reasoning_effort("invented"), None);
    let body = club.build_request(&[ChatMsg::user("again")], &[]);
    assert_eq!(body["reasoning"]["effort"], "low");
}

#[test]
fn per_call_reasoning_effort_does_not_mutate_codex_route_state() {
    let club = reasoning_club();
    let body = club.build_request_with_effort(&[ChatMsg::user("seat")], &[], Some("medium"));
    assert_eq!(body["reasoning"]["effort"], "medium");
    assert_eq!(club.reasoning_effort().as_deref(), Some("high"));

    let body = club.build_request(&[ChatMsg::user("ordinary turn")], &[]);
    assert_eq!(body["reasoning"]["effort"], "high");
}

#[test]
fn legacy_ultra_effort_uses_the_responses_api_xhigh_spelling() {
    let auth = ChatGptAuth {
        access_token: "AT".into(),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    let club = CodexClub::new_with_reasoning(
        "openai",
        "gpt-test",
        auth,
        Some("ultra".into()),
        vec!["high".into(), "ultra".into()],
    );
    let body = club.build_request(&[ChatMsg::user("hi")], &[]);
    assert_eq!(body["reasoning"]["effort"], "xhigh");
    assert_eq!(club.reasoning_effort().as_deref(), Some("xhigh"));
    assert_eq!(
        club.resolved_model_defaults()["reasoning_effort"],
        body["reasoning"]["effort"]
    );
}

#[test]
fn selectable_models_share_rotating_auth_and_session_usage() {
    let auth = ChatGptAuth {
        access_token: "AT".into(),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    let shared = CodexClub::shared_state(auth);
    let sol = CodexClub::new_with_reasoning_shared(
        "openai",
        "sol",
        Arc::clone(&shared),
        Some("low".into()),
        vec!["low".into(), "high".into()],
    );
    let terra = CodexClub::new_with_reasoning_shared(
        "openai",
        "terra",
        Arc::clone(&shared),
        Some("medium".into()),
        vec!["medium".into(), "high".into()],
    );
    assert!(Arc::ptr_eq(&sol.shared, &terra.shared));
    sol.record_usage(Usage {
        input: Some(11),
        output: Some(3),
        reasoning: Some(2),
        ..Usage::default()
    });
    assert_eq!(terra.token_usage().map(|usage| usage.turns), Some(1));
    sol.shared.auth.lock().unwrap().refresh_token = "ROTATED".into();
    assert_eq!(
        terra.shared.auth.lock().unwrap().refresh_token,
        "ROTATED",
        "every model must see the latest rotating refresh token"
    );
}

#[test]
fn token_adopts_credentials_rotated_by_another_process() {
    static NEXT_PATH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = NEXT_PATH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_adopt_{}_{}",
        std::process::id(),
        nonce
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    let fresh_access = fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 }));
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": fresh_access,
                "refresh_token": "disk-rotated-refresh",
                "account_id": "disk-account"
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let stale = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() - 10 })),
        refresh_token: "stale-refresh".into(),
        account_id: "stale-account".into(),
        path: path.clone(),
        disk_snapshot: None,
    };
    let club = CodexClub::new("openai", "test-openai-model", stale);
    let (access, account) = club.token().expect("fresh disk token avoids refresh");
    assert_eq!(access, fresh_access);
    assert_eq!(account, "disk-account");
    assert_eq!(
        club.shared.auth.lock().unwrap().refresh_token,
        "disk-rotated-refresh"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn concurrent_token_reads_on_a_valid_token_share_the_fast_path() {
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_concurrent_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    let fresh_access = fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 }));
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": fresh_access,
                "refresh_token": "r",
                "account_id": "acct"
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let auth = ChatGptAuth::from_path(path.clone()).unwrap();
    let club = Arc::new(CodexClub::new("openai", "test-openai-model", auth));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let c = Arc::clone(&club);
            std::thread::spawn(move || c.token())
        })
        .collect();
    for h in handles {
        let (access, account) = h.join().unwrap().expect("valid token returns");
        assert_eq!(access, fresh_access);
        assert_eq!(account, "acct");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unchanged_stale_disk_does_not_undo_an_in_memory_refresh() {
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_persist_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    let write_auth = |access: &str, refresh: &str| {
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "auth_mode": "chatgpt",
                "tokens": {
                    "access_token": access,
                    "refresh_token": refresh,
                    "account_id": "account"
                }
            }))
            .unwrap(),
        )
        .unwrap();
    };
    write_auth("disk-old-access", "disk-old-refresh");
    let mut auth = ChatGptAuth::from_path(path.clone()).unwrap();

    auth.access_token = "memory-new-access".into();
    auth.refresh_token = "memory-new-refresh".into();
    assert!(!auth.adopt_disk_credentials());
    assert_eq!(auth.access_token, "memory-new-access");
    assert_eq!(auth.refresh_token, "memory-new-refresh");

    write_auth("external-new-access", "external-new-refresh");
    assert!(auth.adopt_disk_credentials());
    assert_eq!(auth.access_token, "external-new-access");
    assert_eq!(auth.refresh_token, "external-new-refresh");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn refresh_conflict_guard_preserves_a_later_disk_rotation() {
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_race_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    let source = ChatGptAuth {
        access_token: "source-access".into(),
        refresh_token: "source-refresh".into(),
        account_id: "source-account".into(),
        path: path.clone(),
        disk_snapshot: None,
    };
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": "later-access",
                "refresh_token": "later-refresh",
                "account_id": "later-account"
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let mut refresh_result = source.clone();
    refresh_result.access_token = "network-response-access".into();
    refresh_result.refresh_token = "network-response-refresh".into();
    assert!(refresh_result.adopt_disk_credentials_changed_since(&source));
    assert_eq!(refresh_result.access_token, "later-access");
    assert_eq!(refresh_result.refresh_token, "later-refresh");
    assert_eq!(refresh_result.account_id, "later-account");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn persist_conflict_guard_never_overwrites_later_disk_credentials() {
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_persist_race_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    let source = ChatGptAuth {
        access_token: "source-access".into(),
        refresh_token: "source-refresh".into(),
        account_id: "source-account".into(),
        path: path.clone(),
        disk_snapshot: None,
    };
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": "later-access",
                "refresh_token": "later-refresh",
                "account_id": "later-account"
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let mut refresh_result = source.clone();
    refresh_result.access_token = "network-response-access".into();
    refresh_result.refresh_token = "network-response-refresh".into();
    refresh_result.persist(None, &source);
    assert_eq!(refresh_result.access_token, "later-access");
    assert_eq!(refresh_result.refresh_token, "later-refresh");
    let disk = ChatGptAuth::from_path(path.clone()).unwrap();
    assert_eq!(disk.access_token, "later-access");
    assert_eq!(disk.refresh_token, "later-refresh");

    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn auth_persist_preserves_permissions_and_leaves_no_shared_temp_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!(
        "angel_codex_auth_mode_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("auth.json");
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": "source-access",
                "refresh_token": "source-refresh",
                "account_id": "source-account"
            }
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    let source = ChatGptAuth::from_path(path.clone()).unwrap();
    let mut refreshed = source.clone();
    refreshed.access_token = "refreshed-access".into();
    refreshed.refresh_token = "refreshed-refresh".into();

    refreshed.persist(None, &source);

    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let disk = ChatGptAuth::from_path(path.clone()).unwrap();
    assert_eq!(disk.access_token, "refreshed-access");
    assert_eq!(disk.refresh_token, "refreshed-refresh");
    let entries = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(entries, [std::ffi::OsString::from("auth.json")]);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn build_request_never_sends_max_output_tokens() {
    for club in [club(), club().sota_tuned()] {
        let body = club.build_request(&[ChatMsg::user("hi")], &[]);
        assert!(
            body.get("max_output_tokens").is_none(),
            "Codex Responses body must not carry max_output_tokens: {body}"
        );
        assert_eq!(
            club.route_metadata().output_budget,
            crate::agent::club::OutputBudgetPolicy::EndpointManaged
        );
    }
}

#[test]
fn catalog_names_the_daybreak_program_each_model_offers() {
    let models = model_catalog_from_str(
        r#"{
  "models": [
    {"slug":"astra","display_name":"Astra","visibility":"list","priority":1,
     "available_access_programs":{"cyber":["standard"]}},
    {"slug":"sol","display_name":"Sol","visibility":"list","priority":2,
     "available_access_programs":{"cyber":["standard","daybreak_red","daybreak_blue"]}},
    {"slug":"luna","display_name":"Luna","visibility":"list","priority":3,
     "available_access_programs":{"cyber":["daybreak_red","some_future_program"]}},
    {"slug":"terra","display_name":"Terra","visibility":"list","priority":4}
  ]
}"#,
    );
    let program = |slug: &str| {
        models
            .iter()
            .find(|model| model.slug == slug)
            .unwrap()
            .daybreak_program()
    };
    assert_eq!(program("astra"), None);
    assert_eq!(
        program("sol"),
        Some("daybreak_blue"),
        "blue first, as Codex picks"
    );
    assert_eq!(program("luna"), Some("daybreak_red"));
    assert_eq!(program("terra"), None);
}

#[test]
fn a_reshaped_access_program_list_costs_only_that_model_its_programs() {
    let models = model_catalog_from_str(
        r#"{
  "models": [
    {"slug":"sol","display_name":"Sol","visibility":"list","priority":1,
     "available_access_programs":null},
    {"slug":"luna","display_name":"Luna","visibility":"list","priority":2,
     "available_access_programs":{"cyber":[{"name":"daybreak_blue"},"daybreak_blue"]}},
    {"slug":"blue","display_name":"Blue","visibility":"list","priority":3,
     "available_access_programs":{"cyber":["daybreak_blue"]}}
  ]
}"#,
    );
    assert_eq!(models.len(), 3, "the catalog survives an odd field");
    assert_eq!(models[0].daybreak_program(), None);
    assert_eq!(models[1].daybreak_program(), Some("daybreak_blue"));
    assert!(models[0].standard_access());
    assert!(!models[2].standard_access());
}

#[test]
fn a_daybreak_seat_sends_its_access_program_and_no_other_seat_does() {
    let plain = club_for("gpt-6-sol").build_request(&[ChatMsg::user("hi")], &[]);
    assert!(plain.get("access_programs").is_none(), "{plain}");
    assert!(
        club_for("gpt-6-sol")
            .resolved_model_defaults()
            .get("access_programs")
            .is_none()
    );

    let mut daybreak = club_for("gpt-6-sol").with_cyber_access_program("daybreak_blue");
    daybreak.name = "daybreak".into();
    assert_eq!(daybreak.provider_label(), "daybreak");
    let body = daybreak.build_request(&[ChatMsg::user("hi")], &[]);
    assert_eq!(
        body["access_programs"],
        serde_json::json!({ "cyber": "daybreak_blue" })
    );
    assert_eq!(body["model"], "gpt-6-sol");
    assert_eq!(
        daybreak.resolved_model_defaults()["access_programs"],
        body["access_programs"]
    );

    let api = CodexClub::api_key_seat(
        "openai-api",
        "gpt-6-sol",
        "https://api.openai.com/v1/responses",
        "sk-test",
        None,
        vec!["low".into()],
        crate::agent::club::RouteMetadata::default(),
    )
    .with_cyber_access_program("daybreak_blue");
    let body = api.build_request(&[ChatMsg::user("hi")], &[]);
    assert!(body.get("access_programs").is_none(), "{body}");
    assert!(
        api.resolved_model_defaults()
            .get("access_programs")
            .is_none()
    );

    let mut model = CodexModelInfo {
        slug: "gpt-6-sol".into(),
        default_reasoning_level: "high".into(),
        supported_reasoning_levels: vec![CodexReasoningLevel {
            effort: "high".into(),
            description: String::new(),
        }],
        ..Default::default()
    };
    model.available_access_programs.cyber = vec!["daybreak_blue".into()];
    let catalog = Arc::new(crate::agent::codex_catalog::CatalogLoad::from_models(
        crate::agent::codex_catalog::Source::Legacy,
        vec![model],
    ));
    let selection = crate::agent::club::codex_selection::Selection {
        model: "gpt-6-sol".into(),
        effort: "high".into(),
        model_source: "catalog",
        effort_source: "catalog",
        error: None,
    };
    let mut entitled = daybreak.with_catalog_selection(selection.clone(), Arc::clone(&catalog));
    assert!(entitled.capture_selection(None).is_ok());
    entitled.cyber_access_program = Some("daybreak_red");
    assert!(
        entitled
            .capture_selection(None)
            .unwrap_err()
            .contains("access program")
    );
    entitled.model = "not-in-catalog".into();
    assert!(entitled.capture_selection(None).is_err());
    let plain = club_for("gpt-6-sol").with_catalog_selection(selection, catalog);
    assert!(
        plain
            .capture_selection(None)
            .unwrap_err()
            .contains("entitled route")
    );
}

fn read_http_request(sock: &mut std::net::TcpStream) -> String {
    use std::io::Read;
    let mut req = Vec::new();
    let mut buf = [0u8; 1024];
    while let Ok(n) = sock.read(&mut buf) {
        if n == 0 {
            break;
        }
        req.extend_from_slice(&buf[..n]);
        if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&req[..pos]).to_ascii_lowercase();
            let need = headers
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if req.len() >= pos + 4 + need {
                break;
            }
        }
    }
    String::from_utf8_lossy(&req).into_owned()
}

#[test]
fn a_silent_responses_stream_runs_until_the_operator_cancels() {
    let _guard = env_lock();
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let Ok((mut sock, _)) = listener.accept() else {
            return;
        };
        let _ = read_http_request(&mut sock);
        let _ = sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        );
        let _ = sock.write_all(
            b"event: response.created\n\
                   data: {\"type\":\"response.created\",\"response\":{}}\n\n",
        );
        let _ = sock.flush();
        let mut buf = [0u8; 64];
        while matches!(sock.read(&mut buf), Ok(n) if n > 0) {}
    });
    let auth = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 })),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    let mut club = CodexClub::new("openai", "test-openai-model", auth);
    club.responses_url_override = Some(format!("http://{addr}"));
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flip = std::sync::Arc::clone(&cancel);
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        flip.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    let reply = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |_| {})
        .expect("an operator cancel keeps what streamed so far");
    let elapsed = started.elapsed();
    assert!(matches!(reply, crate::agent::club::ClubReply::Text(ref t) if t.is_empty()));
    assert!(
        elapsed >= std::time::Duration::from_millis(1400),
        "nothing may end a silent stream before the operator does ({elapsed:?})"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel must abort the blocked read promptly ({elapsed:?})"
    );
    let stats = club.shared.usage.lock().unwrap();
    assert_eq!(
        stats.recent_attempts.back().expect("one receipt").outcome,
        "cancelled"
    );
    drop(canceller.join());
    drop(handle.join());
}

#[test]
fn a_responses_stream_severed_mid_tool_call_is_a_recoverable_incomplete_stream() {
    let _guard = env_lock();
    use std::io::Write;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let Ok((mut sock, _)) = listener.accept() else {
            return;
        };
        let _ = read_http_request(&mut sock);
        let _ = sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n",
        );
        let body = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Reading the header.\"}\n\n\
                    data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"read_file\"}}\n\n";
        let _ = write!(sock, "{:x}\r\n{body}\r\n", body.len());
        let _ = sock.write_all(b"zz\r\ngarbage\r\n");
        let _ = sock.flush();
    });
    let auth = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 })),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    let mut club = CodexClub::new("openai", "test-openai-model", auth);
    club.responses_url_override = Some(format!("http://{addr}"));
    let err = club
        .chat_streaming(
            &[ChatMsg::user("hi")],
            &[],
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .expect_err("a severed stream with a tool call open must fail");
    assert!(
        err.starts_with(crate::agent::club::INCOMPLETE_STREAM_ERR),
        "{err}"
    );
    assert!(err.contains("stream read error"), "{err}");
    drop(handle.join());
}

#[test]
fn a_keep_alive_only_responses_stream_is_never_cut() {
    let _guard = env_lock();
    use std::io::Write;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let Ok((mut sock, _)) = listener.accept() else {
            return;
        };
        let _ = read_http_request(&mut sock);
        let _ = sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        );
        let _ = sock.write_all(b"data: {\"type\":\"response.created\",\"response\":{}}\n\n");
        let _ = sock.flush();
        for _ in 0..12 {
            let _ = sock.write_all(
                b": ping\n\ndata: {\"type\":\"response.in_progress\",\"response\":{}}\n\n",
            );
            let _ = sock.flush();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let _ = sock.write_all(
            b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"done\"}\n\n\
              data: {\"type\":\"response.completed\",\"response\":{}}\n\n",
        );
        let _ = sock.flush();
    });
    let auth = ChatGptAuth {
        access_token: fake_jwt(serde_json::json!({ "exp": now_secs() + 3600 })),
        refresh_token: "RT".into(),
        account_id: "acct".into(),
        path: PathBuf::from("/x"),
        disk_snapshot: None,
    };
    let mut club = CodexClub::new("openai", "test-openai-model", auth);
    club.responses_url_override = Some(format!("http://{addr}"));
    let reply = club
        .chat_streaming(
            &[ChatMsg::user("hi")],
            &[],
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .expect("a thinking model's answer lands");
    assert!(matches!(reply, crate::agent::club::ClubReply::Text(ref t) if t == "done"));
    drop(handle.join());
}

#[test]
fn build_request_maps_system_to_instructions_and_roles() {
    let msgs = vec![
        ChatMsg::system("be terse"),
        ChatMsg::user("hi"),
        ChatMsg::assistant("hello"),
        ChatMsg::user("more"),
    ];
    let body = club().build_request(&msgs, &[]);
    assert_eq!(body["model"], "test-openai-model");
    assert_eq!(body["instructions"], "be terse");
    assert_eq!(body["stream"], true);
    assert_eq!(body["store"], false);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input.len(), 3, "system is lifted out of input");
    assert_eq!(input[0]["role"], "user");
    assert_eq!(input[0]["content"][0]["type"], "input_text");
    assert_eq!(input[0]["content"][0]["text"], "hi");
    assert_eq!(input[1]["role"], "assistant");
    assert_eq!(input[1]["content"][0]["type"], "output_text");
}

#[test]
fn sota_tuned_build_request_keeps_caveman_opt_in() {
    let _guard = env_lock();
    let saved = std::env::var_os("ANGEL_SOTA_CAVEMAN");
    unsafe { std::env::remove_var("ANGEL_SOTA_CAVEMAN") };

    let body = club()
        .sota_tuned()
        .build_request(&[ChatMsg::user("hi")], &[]);
    assert_eq!(body["instructions"], "");

    unsafe { std::env::set_var("ANGEL_SOTA_CAVEMAN", "1") };
    let body = club()
        .sota_tuned()
        .build_request(&[ChatMsg::user("hi")], &[]);
    assert!(
        body["instructions"]
            .as_str()
            .unwrap_or_default()
            .contains("⠵⠁⠵⠉⠵⠋"),
        "{body}"
    );
    assert_eq!(body["input"][0]["role"], "user");
    assert_eq!(body["input"][0]["content"][0]["text"], "hi");

    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_SOTA_CAVEMAN", v) },
        None => unsafe { std::env::remove_var("ANGEL_SOTA_CAVEMAN") },
    }
}

#[test]
fn build_request_preserves_image_attachments_for_responses_api() {
    let msg = ChatMsg::user_with_media(
        "what is this",
        vec![Media::Image {
            mime: "image/png".into(),
            b64: "AAAA".into(),
        }],
    );
    let body = club().build_request(&[msg], &[]);
    let content = body["input"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "input_text");
    assert_eq!(content[0]["text"], "what is this");
    assert_eq!(content[1]["type"], "input_image");
    assert_eq!(content[1]["image_url"], "data:image/png;base64,AAAA");
}

#[test]
fn build_request_advertises_tools_and_preserves_tool_history() {
    let tools = [ToolDef {
        name: "list_dir".into(),
        description: "List files".into(),
        params: serde_json::json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        }),
    }];
    let msgs = vec![
        ChatMsg::user("inspect"),
        ChatMsg::assistant_calls(vec![ToolCall {
            id: "call_1".into(),
            name: "list_dir".into(),
            args: serde_json::json!({ "path": "." }),
        }]),
        ChatMsg::tool("call_1", "README.md\nsrc"),
    ];
    let body = club().build_request(&msgs, &tools);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "list_dir");
    assert_eq!(body["tools"][0]["parameters"]["required"][0], "path");
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["call_id"], "call_1");
    assert_eq!(input[1]["name"], "list_dir");
    assert_eq!(input[1]["arguments"], r#"{"path":"."}"#);
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_1");
    assert_eq!(input[2]["output"], "README.md\nsrc");
}

#[test]
fn build_request_attaches_tool_images_in_function_call_output() {
    let mut tool_msg = ChatMsg::tool(
        "call_vis",
        "[vision_look · 1 image(s) attached natively]\nQuestion: read label",
    );
    tool_msg.attachments = vec![Media::Image {
        mime: "image/jpeg".into(),
        b64: "BBBB".into(),
    }]
    .into();
    let msgs = vec![
        ChatMsg::user("check frame"),
        ChatMsg::assistant_calls(vec![ToolCall {
            id: "call_vis".into(),
            name: "vision_look".into(),
            args: serde_json::json!({ "path": "frame.jpg", "question": "read label" }),
        }]),
        tool_msg,
    ];
    let body = club().build_request(&msgs, &[]);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_vis");
    let output = input[2]["output"]
        .as_array()
        .expect("tool attachments must serialize as Responses content parts");
    assert_eq!(output[0]["type"], "input_text");
    assert!(
        output[0]["text"]
            .as_str()
            .unwrap()
            .contains("read label")
    );
    assert_eq!(output[1]["type"], "input_image");
    assert_eq!(output[1]["image_url"], "data:image/jpeg;base64,BBBB");
}

#[test]
fn sse_events_decode_text_reasoning_done_and_error() {
    let text =
        parse_responses_event(r#"data: {"type":"response.output_text.delta","delta":"Hel"}"#);
    assert!(matches!(text, ResponseEvent::Text(t) if t == "Hel"));
    let summary = parse_responses_event(
        r#"data: {"type":"response.reasoning_summary_text.delta","delta":"think"}"#,
    );
    assert!(matches!(summary, ResponseEvent::ReasoningSummary(s) if s == "think"));
    let reason =
        parse_responses_event(r#"data: {"type":"response.reasoning_text.delta","delta":"raw"}"#);
    assert!(matches!(reason, ResponseEvent::Reasoning(r) if r == "raw"));
    let start = parse_responses_event(
        r#"data: {"type":"response.output_item.added","item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"list_dir"}}"#,
    );
    assert!(matches!(
        start,
        ResponseEvent::ToolCallStart { key, call_id, name }
            if key == "fc_1" && call_id.as_deref() == Some("call_1") && name.as_deref() == Some("list_dir")
    ));
    let delta = parse_responses_event(
        r#"data: {"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"{\"path\""}"#,
    );
    assert!(matches!(
        delta,
        ResponseEvent::ToolArgumentsDelta { key, delta }
            if key == "fc_1" && delta == "{\"path\""
    ));
    let done = parse_responses_event(
        r#"data: {"type":"response.output_item.done","item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"list_dir","arguments":"{\"path\":\".\"}"}}"#,
    );
    assert!(matches!(
        done,
        ResponseEvent::ToolCallDone { key, call }
            if key == "fc_1" && call.id == "call_1" && call.name == "list_dir" && call.args["path"] == "."
    ));
    assert!(matches!(
        parse_responses_event(r#"data: {"type":"response.completed","response":{}}"#),
        ResponseEvent::Done(None)
    ));
    let done_usage = parse_responses_event(
        r#"data: {"type":"response.completed","response":{"usage":{"input_tokens":12,"output_tokens":34,"output_tokens_details":{"reasoning_tokens":8}}}}"#,
    );
    assert!(matches!(
        done_usage,
        ResponseEvent::Done(Some(u)) if u.input == Some(12) && u.output == Some(34) && u.reasoning == Some(8)
    ));
    let incomplete = parse_responses_event(
        r#"data: {"type":"response.completed","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}}"#,
    );
    assert!(matches!(
        incomplete,
        ResponseEvent::Incomplete(m, _)
            if m == "response incomplete: endpoint reported max_output_tokens (plan-managed)"
    ));
    let fail = parse_responses_event(
        r#"data: {"type":"response.failed","response":{"error":{"message":"nope"}}}"#,
    );
    assert!(matches!(fail, ResponseEvent::Failed(m, _) if m == "nope"));
    assert!(matches!(
        parse_responses_event("event: response.output_text.delta"),
        ResponseEvent::Ignore
    ));
    assert!(matches!(
        parse_responses_event(": keep-alive"),
        ResponseEvent::Ignore
    ));
    assert!(matches!(
        parse_responses_event(r#"data: {"type":"response.created"}"#),
        ResponseEvent::Ignore
    ));
}

#[test]
fn response_tool_call_accumulator_builds_calls_from_deltas() {
    let mut calls = ResponseToolCalls::default();
    calls.start(
        "fc_1".into(),
        Some("call_1".into()),
        Some("list_dir".into()),
    );
    calls.push_args("fc_1", r#"{"path""#);
    calls.push_args("fc_1", r#":"."}"#);
    let (out, notes) = calls.into_calls_with_notes();
    assert!(
        notes.is_empty(),
        "a clean stream needs no repair: {notes:?}"
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, "call_1");
    assert_eq!(out[0].name, "list_dir");
    assert_eq!(out[0].args["path"], ".");
}

#[test]
fn response_tool_call_accumulator_merges_item_and_call_ids() {
    let mut calls = ResponseToolCalls::default();
    calls.start(
        "fc_1".into(),
        Some("call_1".into()),
        Some("list_dir".into()),
    );
    calls.set_args("call_1", r#"{"path":"."}"#.into());
    calls.done(
        "fc_1".into(),
        ToolCall {
            id: "call_1".into(),
            name: "list_dir".into(),
            args: serde_json::json!({"path":"."}),
        },
    );

    let (out, notes) = calls.into_calls_with_notes();
    assert!(
        notes.is_empty(),
        "a clean stream needs no repair: {notes:?}"
    );
    assert_eq!(out.len(), 1, "one logical stream item must dispatch once");
    assert_eq!(out[0].id, "call_1");
    assert_eq!(out[0].name, "list_dir");
    assert_eq!(out[0].args["path"], ".");
}

#[test]
fn response_tool_call_accumulator_keeps_multi_call_item_order() {
    let mut calls = ResponseToolCalls::default();
    calls.start(
        "fc_first".into(),
        Some("call_first".into()),
        Some("read_file".into()),
    );
    calls.start(
        "fc_second".into(),
        Some("call_second".into()),
        Some("list_dir".into()),
    );
    calls.done(
        "fc_second".into(),
        ToolCall {
            id: "call_second".into(),
            name: "list_dir".into(),
            args: serde_json::json!({"path":"src"}),
        },
    );
    calls.done(
        "fc_first".into(),
        ToolCall {
            id: "call_first".into(),
            name: "read_file".into(),
            args: serde_json::json!({"path":"Cargo.toml"}),
        },
    );

    let (out, notes) = calls.into_calls_with_notes();
    assert!(
        notes.is_empty(),
        "a clean stream needs no repair: {notes:?}"
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].id, "call_first");
    assert_eq!(out[1].id, "call_second");
}

#[test]
fn response_tool_call_accumulator_notes_repairs_and_drops() {
    let mut calls = ResponseToolCalls::default();
    calls.start("fc_1".into(), Some("call_1".into()), Some("shell".into()));
    calls.push_args("fc_1", r#"{"command":"cmake -S . -B build"}"#);
    calls.done(
        "fc_1".into(),
        ToolCall {
            id: "call_1".into(),
            name: "cargo".into(),
            args: serde_json::json!({"args": "?"}),
        },
    );
    calls.start(
        "fc_2".into(),
        Some("call_2".into()),
        Some("read_file".into()),
    );
    calls.push_args("fc_2", r#"{"path":"a"}"#);
    calls.set_args("fc_2", r#"{"path":"b"}"#.into());
    calls.push_args("output:3", r#"{"path":"src/lib.rs"}"#);

    let (out, notes) = calls.into_calls_with_notes();
    assert_eq!(out.len(), 2, "the unnamed entry cannot dispatch");
    assert_eq!(out[0].name, "cargo", "the completed item wins");
    assert_eq!(out[1].args["path"], "b");
    let kinds: Vec<&str> = notes.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        [
            "tool_name_changed",
            "tool_args_changed",
            "tool_args_replaced",
            "tool_entry_dropped"
        ]
    );
    assert!(
        notes[0].1.contains("started as shell, completed as cargo"),
        "{notes:?}"
    );
    assert!(notes[3].1.contains("src/lib.rs"), "{notes:?}");
}

#[test]
fn format_usage_renders_tokens_and_limits() {
    assert!(format_usage(&UsageStats::default()).is_none());

    let stats = UsageStats {
        turns: 2,
        last: Usage {
            input: Some(100),
            output: Some(50),
            reasoning: Some(20),
            ..Usage::default()
        },
        total_input: 300,
        total_output: 180,
        total_reasoning: 40,
        rate_limits: vec![
            ("x-codex-plan-type".into(), "pro".into()),
            ("x-codex-active-limit".into(), "premium".into()),
            ("x-codex-primary-used-percent".into(), "37".into()),
            ("x-codex-primary-reset-after-seconds".into(), "1185".into()),
            ("x-codex-primary-window-minutes".into(), "300".into()),
        ],
        ..UsageStats::default()
    };
    let out = format_usage(&stats).expect("usage present");
    assert!(out.contains("turns     2"));
    assert!(out.contains("last      in 100 · out 50 · reasoning 20"));
    assert!(out.contains("total 480"));
    assert!(out.contains("mix       in [########....]  63% · out [#####.......]  38%"));
    assert!(out.contains("plan"));
    assert!(out.contains("type      pro · active premium"));
    assert!(out.contains("primary   [####........]  37% · reset 19m · window 5h"));
}

#[test]
fn parse_usage_handles_absent_partial_and_all_zero() {
    assert!(parse_usage(None).is_none());
    let zero = serde_json::json!({ "input_tokens": 0, "output_tokens": 0 });
    assert_eq!(parse_usage(Some(&zero)).unwrap().input, Some(0));
    let only_reasoning = serde_json::json!({
        "output_tokens_details": { "reasoning_tokens": 7 }
    });
    let u = parse_usage(Some(&only_reasoning)).expect("reasoning-only counts");
    assert_eq!((u.input, u.output, u.reasoning), (None, None, Some(7)));
    let input_only = serde_json::json!({ "input_tokens": 5, "output_tokens_details": 9 });
    let u2 = parse_usage(Some(&input_only)).expect("input counts");
    assert_eq!((u2.input, u2.output, u2.reasoning), (Some(5), None, None));
}

#[test]
fn record_usage_accumulates_and_usage_report_renders() {
    let c = club();
    assert!(c.usage_report().is_none());
    assert!(c.token_usage().is_none());
    c.record_usage(Usage {
        input: Some(10),
        output: Some(4),
        reasoning: Some(0),
        ..Usage::default()
    });
    c.record_usage(Usage {
        input: Some(20),
        output: Some(6),
        reasoning: Some(3),
        ..Usage::default()
    });
    let report = c.usage_report().expect("usage after two turns");
    assert!(report.contains("turns     2"));
    assert!(report.contains("last      in 20 · out 6 · reasoning 3"));
    assert!(report.contains("session   in 30 · out 10 · total 40"));
    let usage = c.token_usage().expect("structured usage after two turns");
    assert_eq!(usage.turns, 2);
    assert_eq!(
        (usage.last_input, usage.last_output, usage.last_reasoning),
        (20, 6, 3)
    );
    assert_eq!(
        (usage.total_input, usage.total_output, usage.total_reasoning),
        (30, 10, 3)
    );
}

#[test]
fn format_usage_omits_reasoning_when_zero_and_keeps_plain_limit_labels() {
    let stats = UsageStats {
        turns: 1,
        last: Usage {
            input: Some(8),
            output: Some(2),
            reasoning: Some(0),
            ..Usage::default()
        },
        total_input: 8,
        total_output: 2,
        total_reasoning: 0,
        rate_limits: vec![("ratelimit-remaining".into(), "9".into())],
        ..UsageStats::default()
    };
    let out = format_usage(&stats).expect("present");
    assert!(
        !out.contains("(reasoning"),
        "no reasoning suffix when zero:\n{out}"
    );
    assert!(out.contains("limits    ratelimit remaining 9"));
}

#[test]
fn synth_session_id_is_uuid_shaped() {
    let id = synth_session_id();
    let parts: Vec<&str> = id.split('-').collect();
    assert_eq!(parts.len(), 5);
    assert_eq!(
        parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
        vec![8, 4, 4, 4, 12]
    );
    assert!(id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
}

#[test]
fn default_model_comes_from_env_or_codex_config() {
    let _guard = env_lock();
    let old_env = std::env::var("ANGEL_OPENAI_MODEL").ok();
    let old_home = std::env::var("CODEX_HOME").ok();
    let old_effort = std::env::var("ANGEL_OPENAI_REASONING_EFFORT").ok();
    unsafe { std::env::set_var("ANGEL_OPENAI_MODEL", " env-model ") };
    assert_eq!(CodexClub::default_model().as_deref(), Some("env-model"));

    unsafe { std::env::remove_var("ANGEL_OPENAI_MODEL") };
    let dir = std::env::temp_dir().join(format!(
        "angel_codex_home_{}_{}",
        std::process::id(),
        now_secs()
    ));
    std::fs::create_dir_all(&dir).expect("create temp codex home");
    std::fs::write(dir.join("config.toml"), "model = \"config-model\"\n")
        .expect("write temp config");
    unsafe { std::env::set_var("CODEX_HOME", &dir) };
    assert_eq!(CodexClub::default_model().as_deref(), Some("config-model"));
    let _ = std::fs::remove_dir_all(dir);

    unsafe { std::env::set_var("ANGEL_OPENAI_MODEL", "gpt-5.3-codex-spark") };
    assert_eq!(
        CodexClub::default_model().as_deref(),
        Some("gpt-5.3-codex-spark")
    );
    assert!(CodexClub::resolve_selection().error.is_some());
    assert!(is_private_test_codex_model("gpt-5.3-codex-spark"));
    assert_eq!(
        canonicalize_openai_model("gpt-5.3-codex-spark"),
        OPENAI_LUNA_MODEL
    );

    match old_env {
        Some(v) => unsafe { std::env::set_var("ANGEL_OPENAI_MODEL", v) },
        None => unsafe { std::env::remove_var("ANGEL_OPENAI_MODEL") },
    }
    match old_home {
        Some(v) => unsafe { std::env::set_var("CODEX_HOME", v) },
        None => unsafe { std::env::remove_var("CODEX_HOME") },
    }
    match old_effort {
        Some(v) => unsafe { std::env::set_var("ANGEL_OPENAI_REASONING_EFFORT", v) },
        None => unsafe { std::env::remove_var("ANGEL_OPENAI_REASONING_EFFORT") },
    }
}

#[test]
fn model_catalog_strips_codex_spark_surfaces() {
    let models = model_catalog_from_str(
        r#"{
  "models": [
    {"slug":"gpt-5.6-luna","display_name":"Luna","visibility":"list","priority":1,
     "default_reasoning_level":"max","supported_reasoning_levels":[{"effort":"max","description":"max"}]},
    {"slug":"gpt-5.3-codex-spark","display_name":"Spark","visibility":"list","priority":0,
     "default_reasoning_level":"high","supported_reasoning_levels":[{"effort":"high","description":"h"}]}
  ]
}"#,
    );
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].slug, "gpt-5.6-luna");
    assert!(!models.iter().any(|m| m.slug.contains("spark")));
}

#[test]
fn an_api_key_responses_seat_streams_reasoning_summaries() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let request = read_http_request(&mut sock);
        sock.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Checking the two buckets\"}\n\n\
data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n\
data: {\"type\":\"response.completed\",\"response\":{}}\n\n",
        )
        .unwrap();
        request
    });
    let club = CodexClub::api_key_seat(
        "muse-spark-1.3",
        "muse-spark-1.3",
        format!("http://{addr}/v1/responses"),
        "meta-fixture-key",
        Some("low".into()),
        vec!["minimal".into(), "low".into(), "medium".into()],
        crate::agent::club::RouteMetadata::default(),
    )
    .with_reasoning_summary("detailed");
    let mut reasoning = String::new();
    let reply = club
        .chat_streaming(
            &[ChatMsg::user("fixture")],
            &[],
            &AtomicBool::new(false),
            &mut |delta| {
                if let StreamDelta::Reasoning(text) = delta {
                    reasoning.push_str(text);
                }
            },
        )
        .unwrap();
    assert!(matches!(reply, ClubReply::Text(ref text) if text == "ok"));
    assert_eq!(reasoning, "Checking the two buckets");
    let request = server.join().unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    let head_lc = head.to_ascii_lowercase();
    assert!(head.starts_with("POST /v1/responses "), "{head}");
    assert!(
        head_lc.contains("authorization: bearer meta-fixture-key"),
        "{head}"
    );
    for chatgpt_only in ["chatgpt-account-id", "originator", "session_id"] {
        assert!(!head_lc.contains(chatgpt_only), "{chatgpt_only}: {head}");
    }
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["model"], "muse-spark-1.3");
    assert_eq!(body["reasoning"]["effort"], "low");
    assert_eq!(body["reasoning"]["summary"], "detailed");
}

#[test]
fn responses_tool_commentary_survives_the_next_hop_without_replaying() {
    use serde_json::json;
    let _guard = env_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for (index, text) in [
            Some("Setup passed. Checking the runner."),
            None,
            Some("Finished."),
        ]
        .into_iter()
        .enumerate()
        {
            let (mut sock, _) = listener.accept().unwrap();
            requests.push(read_http_request(&mut sock));
            sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
            if let Some(text) = text {
                writeln!(
                    sock,
                    "data: {}\n",
                    json!({
                        "type": "response.output_text.delta", "delta": text
                    })
                )
                .unwrap();
            }
            if index < 2 {
                writeln!(
                    sock,
                    "data: {}\n",
                    json!({
                        "type": "response.output_item.done", "item": {
                            "type": "function_call", "id": format!("item-{index}"),
                            "call_id": format!("call-{index}"), "name": "inspect",
                            "arguments": "{}"
                        }
                    })
                )
                .unwrap();
            }
            writeln!(
                sock,
                "data: {}\n",
                json!({
                    "type": "response.completed", "response": {}
                })
            )
            .unwrap();
        }
        requests
    });
    let club = CodexClub::api_key_seat(
        "fixture",
        "fixture",
        format!("http://{addr}/responses"),
        "fixture-key",
        None,
        vec![],
        crate::agent::club::RouteMetadata::default(),
    );
    let defs = vec![ToolDef {
        name: "inspect".into(),
        description: "Inspect fixture".into(),
        params: json!({"type": "object", "properties": {}}),
    }];
    let mut history = vec![ChatMsg::user("Check the runner.")];
    for hop in 0..3 {
        crate::agent::club::set_pending_tool_content(Some("stale commentary".into()));
        crate::agent::club::set_pending_tool_reasoning(Some("stale reasoning".into()));
        let mut streamed = String::new();
        let reply = club
            .chat_streaming(&history, &defs, &AtomicBool::new(false), &mut |delta| {
                if let StreamDelta::Content(text) = delta {
                    streamed.push_str(text);
                }
            })
            .unwrap();
        let content = crate::agent::club::take_pending_tool_content();
        assert!(crate::agent::club::take_pending_tool_reasoning().is_none());
        if hop < 2 {
            let ClubReply::Calls(calls) = reply else {
                panic!("expected tool call")
            };
            assert_eq!(calls.len(), 1);
            let expected = (hop == 0).then_some("Setup passed. Checking the runner.");
            assert_eq!(content.as_deref(), expected);
            assert_eq!(streamed, expected.unwrap_or_default());
            let call_id = calls[0].id.clone();
            history.push(ChatMsg::assistant_calls_full(calls, None, content));
            history.push(ChatMsg::tool(call_id, "runner inspected"));
        } else {
            assert!(matches!(reply, ClubReply::Text(ref text) if text == "Finished."));
            assert_eq!(streamed, "Finished.");
            assert!(content.is_none());
        }
    }
    let requests = server.join().unwrap();
    for request in &requests[1..] {
        let body: serde_json::Value =
            serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[1]["role"], "assistant");
        assert_eq!(
            input[1]["content"][0]["text"],
            "Setup passed. Checking the runner."
        );
        assert_eq!(input[2]["type"], "function_call");
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], input[3]["call_id"]);
        assert_eq!(
            input
                .iter()
                .filter(|item| item["role"] == "assistant")
                .count(),
            1
        );
    }
}

fn replay_fixture() -> (Vec<serde_json::Value>, Vec<ToolCall>, &'static str) {
    use serde_json::json;
    let items = vec![
        json!({"type":"reasoning", "id":"rs-fixture", "summary":[], "encrypted_content":"opaque-fixture-state"}),
        json!({"type":"message", "id":"msg-fixture", "role":"assistant", "phase":"commentary", "status":"completed", "content":[{"type":"output_text","text":"Inspecting."}]}),
        json!({"type":"function_call", "id":"fc-fixture", "call_id":"call-fixture", "name":"inspect", "arguments":"{ \"path\" : \"src\" }", "status":"completed"}),
    ];
    let calls = vec![ToolCall {
        id: "call-fixture".into(),
        name: "inspect".into(),
        args: json!({"path":"src"}),
    }];
    (items, calls, "Inspecting.")
}

#[test]
fn responses_native_replay_preserves_wire_items_and_stays_private() {
    let mut route = club();
    route.replay_enabled = true;
    let (items, calls, prose) = replay_fixture();
    let mut history = vec![ChatMsg::system("stable"), ChatMsg::user("inspect")];
    let replay =
        ResponseReplay::new(&route.session_id, &history, &calls, prose, items.clone()).unwrap();
    let mut assistant = ChatMsg::assistant_calls_full(calls, None, Some(prose.into()));
    assistant.responses_replay = Some(replay);
    let no_replay = crate::agent::harness::estimate_tokens(&[assistant.clone()]);
    assert!(
        no_replay > 20,
        "opaque continuation contributes to the conservative budget"
    );
    let serialized = serde_json::to_string(&assistant).unwrap();
    assert!(!serialized.contains("opaque-fixture-state"));
    assert!(!format!("{assistant:?}").contains("opaque-fixture-state"));
    let restored: ChatMsg = serde_json::from_str(&serialized).unwrap();
    assert!(restored.responses_replay.is_none());
    history.push(assistant);
    history.push(ChatMsg::tool("call-fixture", "found"));
    let body = route.build_request(&history, &[]);
    assert_eq!(
        body["include"],
        serde_json::json!(["reasoning.encrypted_content"])
    );
    let input = body["input"].as_array().unwrap();
    assert_eq!(&input[1..4], items.as_slice());
    assert_eq!(input[4]["type"], "function_call_output");
    assert_eq!(input[3]["call_id"], input[4]["call_id"]);
    assert_eq!(input[2]["phase"], "commentary");
    assert_eq!(input[3]["arguments"], "{ \"path\" : \"src\" }");
    assert!(
        !serde_json::to_string(&history)
            .unwrap()
            .contains("encrypted_content")
    );
    history.push(ChatMsg::harness("continue"));
    assert_eq!(
        &route.build_request(&history, &[])["input"]
            .as_array()
            .unwrap()[..5],
        &input[..5]
    );
    route.replay_enabled = false;
    assert!(route.build_request(&history, &[]).get("include").is_none());
    assert!(
        !route
            .build_request(&history, &[])
            .to_string()
            .contains("opaque-fixture-state")
    );
}

#[test]
fn an_api_key_seat_replays_its_reasoning_with_the_legend_on() {
    use crate::tests::TestEnvGuard;
    let _guard = env_lock();
    let _intro = TestEnvGuard::unset("ANGEL_BOOK_INTRO");
    let route = CodexClub::api_key_seat(
        "muse-spark-1.3-contributor",
        "muse-spark-1.3-contributor",
        "http://127.0.0.1:9/v1/responses",
        "key",
        Some("low".into()),
        vec!["minimal".into(), "low".into()],
        crate::agent::club::RouteMetadata::default(),
    )
    .with_reasoning_replay(true);
    let read_file = ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object"}),
    };
    let (items, calls, prose) = replay_fixture();
    let mut history = vec![ChatMsg::system("⠽⠙"), ChatMsg::user("inspect")];
    let replay =
        ResponseReplay::new(&route.session_id, &history, &calls, prose, items.clone()).unwrap();
    let mut assistant = ChatMsg::assistant_calls_full(calls, None, Some(prose.into()));
    assistant.responses_replay = Some(replay);
    history.push(assistant);
    history.push(ChatMsg::tool("call-fixture", "found"));
    let body = route.build_request(&history, std::slice::from_ref(&read_file));
    assert!(
        body["instructions"]
            .as_str()
            .unwrap()
            .contains(crate::agent::harness::book::introduction::LEAD),
        "the legend is on: {body}"
    );
    assert_eq!(
        body["include"],
        serde_json::json!(["reasoning.encrypted_content"])
    );
    let input = body["input"].as_array().unwrap();
    assert_eq!(&input[1..4], items.as_slice(), "{body}");
    assert_eq!(input[4]["type"], "function_call_output");
    assert!(body.get("prompt_cache_key").is_none());
    let keyed = route.with_prompt_cache_key();
    let first = keyed.build_request(&history, std::slice::from_ref(&read_file));
    history.push(ChatMsg::harness("continue"));
    let next = keyed.build_request(&history, std::slice::from_ref(&read_file));
    assert!(
        first["prompt_cache_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    assert_eq!(
        first["prompt_cache_key"], next["prompt_cache_key"],
        "one key per session"
    );
}

fn assert_responses_input_prefix(
    label: &str,
    previous: &serde_json::Value,
    next: &serde_json::Value,
) {
    let previous_items = previous["input"]
        .as_array()
        .unwrap_or_else(|| panic!("{label}: previous input must be a JSON array: {previous}"));
    let next_items = next["input"]
        .as_array()
        .unwrap_or_else(|| panic!("{label}: next input must be a JSON array: {next}"));
    assert!(
        !previous_items.is_empty(),
        "{label}: a growing conversation always carries input items"
    );
    assert!(
        next_items.len() > previous_items.len(),
        "{label}: request N+1 must append an item ({} -> {})",
        previous_items.len(),
        next_items.len()
    );
    let previous = serde_json::to_string(&previous["input"]).expect("serialize previous input");
    let next = serde_json::to_string(&next["input"]).expect("serialize next input");
    let stable = previous
        .strip_suffix(']')
        .unwrap_or_else(|| panic!("{label}: input must serialize as a JSON array: {previous}"));
    assert!(
        next.starts_with(stable),
        "{label}: request N's input is not a byte-identical prefix of request N+1's\n\
         previous: {previous}\nnext: {next}"
    );
    assert_eq!(
        next.as_bytes().get(stable.len()),
        Some(&b','),
        "{label}: request N's input is only a string prefix, not a whole-array prefix\n\
         previous: {previous}\nnext: {next}"
    );
}

fn assert_responses_turn_present(label: &str, body: &serde_json::Value, needle: &str) {
    assert!(
        body["input"].to_string().contains(needle),
        "{label}: `{needle}` is missing from the request that should carry it: {}",
        body["input"]
    );
}

fn responses_tool() -> ToolDef {
    ToolDef {
        name: "inspect".into(),
        description: "Read a file".into(),
        params: serde_json::json!({
            "type": "object",
            "properties": {"path": {"type": "string"}},
            "required": ["path"]
        }),
    }
}

fn responses_call(id: &str, path: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: "inspect".into(),
        args: serde_json::json!({"path": path}),
    }
}

fn responses_growing_hops() -> Vec<Vec<ChatMsg>> {
    let hop1 = vec![
        ChatMsg::system("stable policy"),
        ChatMsg::user("inspect src/main.rs"),
    ];
    let mut hop2 = hop1.clone();
    hop2.push(ChatMsg::assistant_calls_with_reasoning(
        vec![responses_call("call-a", "src/main.rs")],
        Some("read the entry point before editing".into()),
    ));
    hop2.push(ChatMsg::tool("call-a", "fn main() {}"));
    let mut hop3 = hop2.clone();
    hop3.push(ChatMsg::assistant_with_reasoning(
        "The entry point is trivial.",
        Some("the entry point is trivial".into()),
    ));
    hop3.push(ChatMsg::user("now read the tests"));
    let mut hop4 = hop3.clone();
    hop4.push(ChatMsg::assistant_calls_with_reasoning(
        vec![responses_call("call-b", "tests/cli.rs")],
        Some("read the tests before claiming a pass".into()),
    ));
    hop4.push(ChatMsg::tool("call-b", "tests: 3 passed"));
    vec![hop1, hop2, hop3, hop4]
}

fn assert_chatgpt_turns_present(bodies: &[serde_json::Value]) {
    assert_eq!(bodies.len(), 4, "the fixture grows through four hops");
    assert_responses_turn_present("chatgpt responses", &bodies[0], "inspect src/main.rs");
    assert_responses_turn_present("chatgpt responses", &bodies[1], "call-a");
    assert_responses_turn_present("chatgpt responses", &bodies[1], "fn main() {}");
    assert_responses_turn_present(
        "chatgpt responses",
        &bodies[2],
        "The entry point is trivial.",
    );
    assert_responses_turn_present("chatgpt responses", &bodies[2], "now read the tests");
    assert_responses_turn_present("chatgpt responses", &bodies[3], "call-b");
    assert_responses_turn_present("chatgpt responses", &bodies[3], "tests: 3 passed");
}

#[test]
fn responses_chatgpt_input_stays_a_byte_prefix_as_the_turn_grows() {
    let _lock = env_lock();
    let _env = PrefixEnv::scrub(PREFIX_ENV);
    let route = club();
    let tool = responses_tool();
    let tools = std::slice::from_ref(&tool);
    let bodies = responses_growing_hops()
        .iter()
        .map(|history| route.build_request_with_effort(history, tools, Some("high")))
        .collect::<Vec<_>>();
    for wave in bodies.windows(2) {
        assert_responses_input_prefix("chatgpt responses", &wave[0], &wave[1]);
    }
    assert_chatgpt_turns_present(&bodies);
    let instructions = bodies[0]["instructions"]
        .as_str()
        .expect("the ChatGPT Responses seat always sends instructions");
    assert!(
        !instructions.is_empty(),
        "the ChatGPT Responses seat always sends non-empty instructions"
    );
    for body in &bodies[1..] {
        assert_eq!(
            body["instructions"].as_str(),
            Some(instructions),
            "instructions precede input in the cached prefix and must not drift"
        );
    }
}

fn serve_responses(
    listener: std::net::TcpListener,
    expected: usize,
) -> std::thread::JoinHandle<Vec<serde_json::Value>> {
    use std::io::Write;
    std::thread::spawn(move || {
        let mut bodies = Vec::with_capacity(expected);
        for _ in 0..expected {
            let (mut sock, _) = listener.accept().expect("responses connection");
            sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let request = read_http_request(&mut sock);
            let body = request
                .split_once("\r\n\r\n")
                .map(|(_, body)| body)
                .expect("a Responses request body");
            bodies.push(serde_json::from_str(body).expect("a JSON Responses request body"));
            sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
                  data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n\
                  data: {\"type\":\"response.completed\",\"response\":{}}\n\n",
            )
            .unwrap();
        }
        bodies
    })
}

#[test]
fn responses_muse_input_stays_a_byte_prefix_when_reasoning_replays() {
    let _lock = env_lock();
    let _env = PrefixEnv::scrub(PREFIX_ENV);
    let _clubs = crate::tests::TestEnvGuard::set("ANGEL_API_CLUBS", "meta");
    let _key = crate::tests::TestEnvGuard::set("ANGEL_META_KEY", "test-key");
    let _model = crate::tests::TestEnvGuard::set("ANGEL_META_MODEL", "muse-spark-1.3-contributor");
    let session = "prefix-muse-session";
    let _session = crate::tests::TestEnvGuard::set("ANGEL_OPENAI_SESSION_ID", session);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}/v1");
    let _url = crate::tests::TestEnvGuard::set("ANGEL_META_URL", &url);
    let (_, route, _) = crate::agent::club::optional_meta_http_club()
        .expect("with a key and the allowlist entry, the Muse seat exists");

    let (items, calls, prose) = replay_fixture();
    let tool = responses_tool();
    let tools = std::slice::from_ref(&tool);
    let mut history = vec![
        ChatMsg::system("stable policy"),
        ChatMsg::user("inspect src/main.rs"),
    ];
    let replay = ResponseReplay::new(session, &history, &calls, prose, items)
        .expect("the fixture replay validates against its prefix");
    let mut assistant = ChatMsg::assistant_calls_full(calls, None, Some(prose.into()));
    assistant.responses_replay = Some(replay);
    history.push(assistant);
    history.push(ChatMsg::tool("call-fixture", "found"));
    let mut hops = vec![history.clone()];
    history.push(ChatMsg::assistant_with_reasoning(
        "The entry point is trivial.",
        Some("the entry point is trivial".into()),
    ));
    history.push(ChatMsg::user("now read the tests"));
    hops.push(history.clone());
    history.push(ChatMsg::assistant_calls_with_reasoning(
        vec![responses_call("call-b", "tests/cli.rs")],
        Some("read the tests before claiming a pass".into()),
    ));
    history.push(ChatMsg::tool("call-b", "tests: 3 passed"));
    hops.push(history);

    let server = serve_responses(listener, hops.len());
    for history in &hops {
        route
            .chat_streaming(history, tools, &AtomicBool::new(false), &mut |_| {})
            .expect("the production Muse seat answers every hop");
    }
    let bodies = server.join().expect("responses fixture server");

    for wave in bodies.windows(2) {
        assert_responses_input_prefix("muse responses", &wave[0], &wave[1]);
    }
    assert_responses_turn_present("muse responses", &bodies[0], "call-fixture");
    assert_responses_turn_present("muse responses", &bodies[0], "found");
    assert_responses_turn_present("muse responses", &bodies[1], "The entry point is trivial.");
    assert_responses_turn_present("muse responses", &bodies[1], "now read the tests");
    assert_responses_turn_present("muse responses", &bodies[2], "call-b");
    assert_responses_turn_present("muse responses", &bodies[2], "tests: 3 passed");
    assert_eq!(
        bodies[0]["include"],
        serde_json::json!(["reasoning.encrypted_content"]),
        "the production Muse seat must ask for and replay its encrypted reasoning"
    );
    assert_eq!(
        bodies[0]["model"], "muse-spark-1.3-contributor",
        "the production seat sends the pinned model"
    );
    for body in &bodies {
        assert!(
            body["input"].to_string().contains("opaque-fixture-state"),
            "the replayed reasoning is on the wire: {}",
            body["input"]
        );
    }
    let first_key = bodies[0]["prompt_cache_key"]
        .as_str()
        .unwrap_or_else(|| panic!("Muse must send a string prompt_cache_key: {}", bodies[0]));
    assert!(
        !first_key.is_empty(),
        "Muse's prompt_cache_key must not be empty"
    );
    let instructions = bodies[0]["instructions"]
        .as_str()
        .unwrap_or_else(|| panic!("Muse must send string instructions: {}", bodies[0]));
    assert!(
        !instructions.is_empty(),
        "Muse's instructions must not be empty"
    );
    for body in &bodies {
        let key = body["prompt_cache_key"]
            .as_str()
            .unwrap_or_else(|| panic!("every Muse hop must carry a string key: {body}"));
        assert!(!key.is_empty(), "an empty key caches nothing");
        assert_eq!(key, first_key, "one key per session");
        assert_eq!(
            body["instructions"].as_str(),
            Some(instructions),
            "instructions precede input in the cached prefix and must not drift"
        );
    }
}

#[test]
fn responses_native_replay_invalidates_on_history_or_route_changes() {
    let mut route = club();
    route.replay_enabled = true;
    let (items, calls, prose) = replay_fixture();
    let mut history = vec![ChatMsg::system("stable"), ChatMsg::user("inspect")];
    let mut assistant = ChatMsg::assistant_calls_full(calls.clone(), None, Some(prose.into()));
    assistant.responses_replay =
        ResponseReplay::new(&route.session_id, &history, &calls, prose, items);
    history.push(assistant);
    history.push(ChatMsg::tool("call-fixture", "found"));
    let native = |history: &[ChatMsg]| {
        route
            .build_request(history, &[])
            .to_string()
            .contains("opaque-fixture-state")
    };
    assert!(
        native(&history.clone()),
        "Arc-backed live clones preserve the exact prefix"
    );
    let mut changed = history.clone();
    changed[0] = ChatMsg::system("new compact summary");
    assert!(!native(&changed));
    let mut changed = history.clone();
    changed.remove(0);
    assert!(!native(&changed));
    let mut changed = history.clone();
    Arc::make_mut(&mut changed[2].tool_calls)[0].id = "repaired-call".into();
    assert!(!native(&changed));
    let mut changed = history.clone();
    Arc::make_mut(&mut changed[2].tool_calls)[0].args = serde_json::json!({"path":"other"});
    assert!(!native(&changed));
    let mut changed = history.clone();
    changed[1].content = "Inspect".into();
    assert!(!native(&changed));
    let mut changed = history.clone();
    changed[1].attachments = vec![Media::Image {
        mime: "image/png".into(),
        b64: "changed-image".into(),
    }]
    .into();
    assert!(!native(&changed));
    let mut changed = history.clone();
    changed[2].content = "changed commentary".into();
    assert!(!native(&changed));
    assert!(
        !club()
            .build_request(&history, &[])
            .to_string()
            .contains("opaque-fixture-state")
    );
    let other = CodexClub::api_key_seat(
        "other-provider",
        "other-model",
        "http://127.0.0.1:9/v1/responses",
        "other-provider-fixture",
        None,
        vec!["low".into()],
        crate::agent::club::RouteMetadata::default(),
    )
    .with_reasoning_replay(true);
    assert!(
        !other
            .build_request(&history, &[])
            .to_string()
            .contains("opaque-fixture-state")
    );
}

#[test]
fn responses_native_replay_requires_complete_matching_output() {
    use serde_json::json;
    let route = club();
    let prefix = vec![ChatMsg::user("inspect")];
    let (items, calls, prose) = replay_fixture();
    assert!(
        ResponseReplay::new(
            &route.session_id,
            &prefix,
            &calls,
            "different",
            items.clone()
        )
        .is_none()
    );
    assert!(
        ResponseReplay::new(
            &route.session_id,
            &prefix,
            &calls,
            prose,
            items[..2].to_vec()
        )
        .is_none()
    );
    let mut missing_encrypted = items.clone();
    missing_encrypted[0]
        .as_object_mut()
        .unwrap()
        .remove("encrypted_content");
    assert!(
        ResponseReplay::new(&route.session_id, &prefix, &calls, prose, missing_encrypted).is_none()
    );
    let mut collector = replay::ReplayItems::default();
    for (index, item) in items.iter().enumerate().rev() {
        collector.observe(&format!(
            "data: {}",
            json!({"type":"response.output_item.done", "output_index":index, "item":item})
        ));
    }
    assert_eq!(
        collector.finish(),
        items,
        "output indexes preserve native item order"
    );
    let mut collector = replay::ReplayItems::default();
    collector.observe(&format!(
        "data: {}",
        json!({"type":"response.output_item.done", "output_index":0, "item":items[0]})
    ));
    collector.observe(&format!(
        "data: {}",
        json!({"type":"response.completed", "response":{"output":items}})
    ));
    assert_eq!(
        collector.finish(),
        items,
        "terminal output replaces partial done events without duplication"
    );
    let mut collector = replay::ReplayItems::default();
    collector.observe(&format!(
        "data: {}",
        json!({"type":"response.completed", "response":{"output":[{"type":"unsupported"}]}})
    ));
    assert!(collector.finish().is_empty());
    for status in ["in_progress", "incomplete"] {
        let mut partial = items.clone();
        partial[2]["status"] = json!(status);
        let mut collector = replay::ReplayItems::default();
        collector.observe(&format!(
            "data: {}",
            json!({"type":"response.completed", "response":{"output":partial}})
        ));
        assert!(collector.finish().is_empty());
    }
}

#[test]
fn responses_native_replay_flows_from_stream_to_next_request() {
    use serde_json::json;
    let _guard = env_lock();
    let (items, _, prose) = replay_fixture();
    let expected = items.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for hop in 0..2 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            requests.push(read_http_request(&mut socket));
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
            if hop == 0 {
                writeln!(
                    socket,
                    "data: {}\n",
                    json!({"type":"response.output_text.delta","delta":prose})
                )
                .unwrap();
                for (index, item) in items.iter().enumerate() {
                    writeln!(
                        socket,
                        "data: {}\n",
                        json!({"type":"response.output_item.done","output_index":index,"item":item})
                    )
                    .unwrap();
                }
            }
            writeln!(socket, "data: {}\n", json!({"type":"response.completed","response":{"output":if hop == 0 {items.clone()} else {vec![]}}})).unwrap();
        }
        requests
    });
    let mut route = club();
    route.shared.auth.lock().unwrap().access_token = fake_jwt(json!({"exp":now_secs()+3600}));
    route.responses_url_override = Some(format!("http://{addr}/responses"));
    route.replay_enabled = true;
    let mut history = vec![ChatMsg::user("inspect")];
    let mut visible = String::new();
    let reply = route
        .chat_streaming(&history, &[], &AtomicBool::new(false), &mut |delta| {
            if let StreamDelta::Content(text) | StreamDelta::Reasoning(text) = delta {
                visible.push_str(text);
            }
        })
        .unwrap();
    assert_eq!(visible, prose);
    let ClubReply::Calls(calls) = reply else {
        panic!("expected calls")
    };
    let mut assistant =
        ChatMsg::assistant_calls_full(calls, None, crate::agent::club::take_pending_tool_content());
    assistant.responses_replay = crate::agent::club::take_pending_responses_replay();
    assert!(assistant.responses_replay.is_some());
    assert!(crate::agent::club::take_pending_responses_replay().is_none());
    history.push(assistant);
    history.push(ChatMsg::tool("call-fixture", "found"));
    route.chat(&history, &[]).unwrap();
    assert!(crate::agent::club::take_pending_responses_replay().is_none());
    let requests = server.join().unwrap();
    let second: serde_json::Value =
        serde_json::from_str(requests[1].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(
        &second["input"].as_array().unwrap()[1..4],
        expected.as_slice()
    );
}

#[test]
fn responses_native_replay_clears_stale_state_on_cancel_or_unsuccessful_streams() {
    use serde_json::json;
    let _guard = env_lock();
    let (items, calls, prose) = replay_fixture();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for end in ["", "response.failed", "response.incomplete"] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            read_http_request(&mut socket);
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
            writeln!(
                socket,
                "data: {}\n",
                json!({"type":"response.output_item.done","output_index":0,"item":items[0]})
            )
            .unwrap();
            if !end.is_empty() {
                let _ = writeln!(
                    socket,
                    "data: {}\n",
                    json!({"type":end,"response":{"output":items}})
                );
            }
        }
    });
    let mut route = club();
    route.shared.auth.lock().unwrap().access_token = fake_jwt(json!({"exp":now_secs()+3600}));
    route.responses_url_override = Some(format!("http://{addr}/responses"));
    route.replay_enabled = true;
    let history = vec![ChatMsg::user("inspect")];
    for index in 0..4 {
        let (items, _, _) = replay_fixture();
        crate::agent::club::set_pending_responses_replay(ResponseReplay::new(
            &route.session_id,
            &history,
            &calls,
            prose,
            items,
        ));
        let result = route.chat_streaming(&history, &[], &AtomicBool::new(index == 3), &mut |_| {});
        if index < 3 {
            assert!(result.is_err());
        }
        assert!(crate::agent::club::take_pending_responses_replay().is_none());
    }
    server.join().unwrap();
}

#[test]
#[ignore = "request preparation timing diagnostic, not a latency assertion"]
fn responses_native_replay_preparation_diagnostic() {
    for bytes in [256usize, 2 * 1024 * 1024] {
        let mut route = club();
        let mut history = vec![ChatMsg::system("stable"), ChatMsg::user("x".repeat(bytes))];
        let (items, calls, prose) = replay_fixture();
        let mut assistant = ChatMsg::assistant_calls_full(calls.clone(), None, Some(prose.into()));
        assistant.responses_replay =
            ResponseReplay::new(&route.session_id, &history, &calls, prose, items);
        history.push(assistant);
        history.push(ChatMsg::tool("call-fixture", "found"));
        let mut results = Vec::new();
        for enabled in [false, true] {
            route.replay_enabled = enabled;
            let started = std::time::Instant::now();
            for _ in 0..16 {
                std::hint::black_box(route.build_request(&history, &[]));
            }
            results.push(started.elapsed().as_micros());
        }
        eprintln!(
            "native replay preparation debug, 16 requests, user_bytes={bytes}: disabled={}us enabled={}us",
            results[0], results[1]
        );
    }
}

#[test]
fn the_legend_reaches_the_responses_wire() {
    let _guard = crate::tests::env_lock();
    let _unset = crate::tests::TestEnvGuard::unset("ANGEL_BOOK_INTRO");
    let read_file = crate::agent::club::ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object"}),
    };
    let call = vec![crate::agent::club::ToolCall {
        id: "a".to_string(),
        name: "run_tests".to_string(),
        args: serde_json::json!({}),
    }];
    let history = vec![
        ChatMsg::user("Fix the failing test."),
        ChatMsg::assistant_calls(call),
        ChatMsg::tool("a", "tests: 0 passed, 1 failed\n⠧⠉"),
    ];
    let body = club().build_request(&history, &[read_file]);
    assert!(
        body["input"]
            .to_string()
            .contains("fix the first diagnostic before the next edit"),
        "{body}"
    );
    let bare = club().build_request(&history, &[]);
    assert!(
        !bare["input"]
            .to_string()
            .contains("fix the first diagnostic before the next edit")
    );
}

#[test]
fn an_openai_seat_stands_on_its_vendor_autonomy_page() {
    use crate::agent::harness::book::introduction::LEAD;
    use crate::tests::TestEnvGuard;
    let _guard = crate::tests::env_lock();
    let _intro = TestEnvGuard::unset("ANGEL_BOOK_INTRO");
    let _profile = TestEnvGuard::unset("ANGEL_SEAT_PROFILE");
    let read_file = crate::agent::club::ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object"}),
    };
    let tools = std::slice::from_ref(&read_file);
    let call = vec![crate::agent::club::ToolCall {
        id: "a".to_string(),
        name: "run_tests".to_string(),
        args: serde_json::json!({}),
    }];
    let hop1 = vec![ChatMsg::system("You are angel."), ChatMsg::user("Fix it.")];
    let mut hop2 = hop1.clone();
    hop2.push(ChatMsg::assistant_calls(call));
    hop2.push(ChatMsg::tool("a", "tests: 0 passed, 1 failed\n⠧⠉"));

    let sol = club_for("gpt-6.1-sol");
    let body = sol.build_request(&hop1, tools);
    let instructions = body["instructions"].as_str().unwrap();
    assert!(
        instructions.starts_with("You are angel.\n\n⡞⠙⠓\n\nEmit no prose between tool calls;"),
        "{instructions}"
    );
    assert!(
        instructions.contains("Before answering, independently verify the actual deliverables written to disk"),
        "{instructions}"
    );
    assert!(
        instructions.ends_with(&format!(
            "\n\n{LEAD}\n⡞⠙⠓ Do not settle for a partial or \"helpful enough\" solution that does not fully satisfy the user's task to save time, effort or tokens."
        )),
        "{instructions}"
    );
    let later = sol.build_request(&hop2, tools);
    assert_eq!(later["instructions"], body["instructions"]);
    let input = later["input"].to_string();
    assert!(input.contains("fix the first diagnostic"), "{input}");
    assert!(!input.contains(LEAD), "the lead is said once: {input}");

    for (club, tools) in [
        (club_for("muse-spark-1.3"), tools),
        (club_for("gpt-6.1-sol"), &[][..]),
    ] {
        assert_eq!(
            club.build_request(&hop1, tools)["instructions"],
            "You are angel."
        );
    }
    let _off = TestEnvGuard::set("ANGEL_SEAT_PROFILE", "0");
    assert_eq!(
        sol.build_request(&hop1, tools)["instructions"],
        "You are angel."
    );
}

#[test]
#[cfg(target_os = "linux")]
fn responses_calls_reuse_one_provider_connection() {
    use std::io::Write;
    let _guard = env_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        for answer in ["first", "second"] {
            let request = read_http_request(&mut sock);
            assert!(
                request.starts_with("POST"),
                "no request on the kept connection: {request:?}"
            );
            let events = format!(
                "data: {{\"type\":\"response.output_text.delta\",\"delta\":\"{answer}\"}}\n\n\
data: {{\"type\":\"response.completed\",\"response\":{{}}}}\n\n"
            );
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{events}\r\n0\r\n\r\n",
                events.len()
            )
            .unwrap();
            sock.flush().unwrap();
        }
        listener.set_nonblocking(true).unwrap();
        assert!(
            listener.accept().is_err(),
            "a Responses call opened a second connection"
        );
    });
    let club = CodexClub::api_key_seat(
        "muse-spark-1.3",
        "muse-spark-1.3",
        format!("http://{addr}/v1/responses"),
        "meta-fixture-key",
        Some("low".into()),
        vec!["minimal".into(), "low".into(), "medium".into()],
        crate::agent::club::RouteMetadata::default(),
    );
    for answer in ["first", "second"] {
        let reply = club
            .chat_streaming(
                &[ChatMsg::user("fixture")],
                &[],
                &AtomicBool::new(false),
                &mut |_| {},
            )
            .unwrap();
        assert!(
            matches!(&reply, ClubReply::Text(text) if text == answer),
            "{reply:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    server.join().unwrap();
}

fn chunked_responses_answer(answer: &str) -> String {
    let events = format!(
        "data: {{\"type\":\"response.output_text.delta\",\"delta\":\"{answer}\"}}\n\n\
data: {{\"type\":\"response.completed\",\"response\":{{}}}}\n\n"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{events}\r\n0\r\n\r\n",
        events.len()
    )
}

fn drop_socket(sock: std::net::TcpStream, rst: bool) {
    if rst {
        use std::os::unix::io::AsRawFd;
        let linger = libc::linger {
            l_onoff: 1,
            l_linger: 0,
        };
        unsafe {
            libc::setsockopt(
                sock.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_LINGER,
                &linger as *const libc::linger as *const libc::c_void,
                std::mem::size_of::<libc::linger>() as libc::socklen_t,
            );
        }
    }
    drop(sock);
}

#[test]
#[cfg(target_os = "linux")]
fn a_responses_call_survives_a_provider_closed_kept_connection() {
    use std::io::Write;
    let _guard = env_lock();
    for crossing in [false, true] {
        for rst in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let mut requests = Vec::new();
                let (mut kept, _) = listener.accept().unwrap();
                kept.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                requests.push(read_http_request(&mut kept));
                kept.write_all(chunked_responses_answer("first").as_bytes())
                    .unwrap();
                if crossing {
                    requests.push(read_http_request(&mut kept));
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                drop_socket(kept, rst);
                let (mut fresh, _) = listener.accept().unwrap();
                fresh
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                requests.push(read_http_request(&mut fresh));
                fresh
                    .write_all(chunked_responses_answer("second").as_bytes())
                    .unwrap();
                listener.set_nonblocking(true).unwrap();
                assert!(listener.accept().is_err(), "a third connection");
                requests
            });
            let club = CodexClub::api_key_seat(
                "muse-spark-1.3",
                "muse-spark-1.3",
                format!("http://{addr}/v1/responses"),
                "meta-fixture-key",
                Some("low".into()),
                vec!["minimal".into(), "low".into(), "medium".into()],
                crate::agent::club::RouteMetadata::default(),
            );
            let call = || {
                club.chat_streaming(
                    &[ChatMsg::user("fixture")],
                    &[],
                    &AtomicBool::new(false),
                    &mut |_| {},
                )
            };
            let first = call().unwrap();
            assert!(
                matches!(&first, ClubReply::Text(text) if text == "first"),
                "{first:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(400));
            let second = call();
            assert!(
                matches!(&second, Ok(ClubReply::Text(text)) if text == "second"),
                "crossing={crossing} rst={rst}: {second:?}"
            );
            let requests = server.join().unwrap();
            assert_eq!(
                requests.len(),
                if crossing { 3 } else { 2 },
                "crossing={crossing} rst={rst}"
            );
            if crossing {
                let body =
                    |request: &String| request.split_once("\r\n\r\n").map(|(_, b)| b.to_string());
                assert_eq!(
                    body(&requests[1]),
                    body(&requests[2]),
                    "the resend carries the same body"
                );
            }
        }
    }
}

#[test]
fn a_responses_retry_veto_reaches_the_error() {
    use std::io::Write;
    let _guard = env_lock();
    for (header, vetoed) in [(Some("false"), true), (Some("true"), false), (None, false)] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut sock);
            let body = r#"{"error":{"message":"overloaded"}}"#;
            let header = header
                .map(|value| format!("x-should-retry: {value}\r\n"))
                .unwrap_or_default();
            write!(
                sock,
                "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let club = CodexClub::api_key_seat(
            "muse-spark-1.3",
            "muse-spark-1.3",
            format!("http://{addr}/v1/responses"),
            "meta-fixture-key",
            Some("low".into()),
            vec!["minimal".into(), "low".into(), "medium".into()],
            crate::agent::club::RouteMetadata::default(),
        );
        let error = club
            .chat_streaming(
                &[ChatMsg::user("fixture")],
                &[],
                &AtomicBool::new(false),
                &mut |_| {},
            )
            .expect_err("a 503");
        server.join().unwrap();
        assert_eq!(
            error.contains(crate::agent::club::PROVIDER_RETRY_VETO),
            vetoed,
            "{error}"
        );
        assert!(error.contains("HTTP 503"), "{error}");
    }
}

#[test]
fn responses_shared_parse_preserves_replay_raw_gate_and_reset() {
    let done = r#"data: {"type":"response.output_item.done","output_index":0,"item":{"type":"message","status":"completed","content":[{"type":"output_text","text":"first"}]}}"#;
    let escaped = r#"data: {"type":"response.\u0063ompleted","response":{"output":[{"type":"reasoning","status":"completed"}]}}"#;
    let escaped_with_literal = r#"data: {"type":"response.\u0063ompleted","hint":"response.completed","response":{"output":[{"type":"reasoning","status":"completed"}]}}"#;
    let reset = r#"data: {"type":"response.completed","response":{"output":null}}"#;
    let mut collector = replay::ReplayItems::default();
    for line in [done, escaped] {
        collector.observe_parsed(&events::ParsedResponsesLine::new(line));
    }
    assert_eq!(collector.finish()[0]["type"], "message");
    let mut collector = replay::ReplayItems::default();
    for line in [done, escaped_with_literal] {
        collector.observe_parsed(&events::ParsedResponsesLine::new(line));
    }
    assert_eq!(collector.finish()[0]["type"], "reasoning");
    let mut collector = replay::ReplayItems::default();
    for line in [done, escaped_with_literal, reset] {
        collector.observe_parsed(&events::ParsedResponsesLine::new(line));
    }
    assert_eq!(collector.finish()[0]["type"], "message");
}

#[test]
fn responses_error_preserves_gateway_contract_fields() {
    let stop_body = r#"{"error":{"message":"Budget exhausted"},"code":"model_budget_exhausted","run_action":"stop","retryable":false}"#;
    let stop_err = describe_response_error(402, stop_body, false);
    assert!(
        crate::agent::club::error_indicates_gateway_stop(&stop_err),
        "gateway stop must survive Responses error formatting: {stop_err}"
    );
    let resv_body = r#"{"error":{"message":"Reservation exceeds remaining budget"},"code":"model_reservation_exceeds_remaining_budget","run_action":"continue","available_usd":0.52,"required_reservation_usd":0.81}"#;
    let resv_err = describe_response_error(400, resv_body, false);
    assert!(
        crate::agent::club::error_indicates_reservation_exceeds(&resv_err),
        "gateway reservation must survive Responses error formatting: {resv_err}"
    );
    let parsed = crate::agent::club::reservation_refusal(&resv_err)
        .expect("reservation refusal fields must parse from Responses error");
    assert!((parsed.required - 0.81).abs() < 1e-6, "{parsed:?}");
    assert!((parsed.available - 0.52).abs() < 1e-6, "{parsed:?}");
}

#[test]
fn openrouter_provider_routing_applies_only_to_openrouter_urls() {
    let _guard = crate::tests::env_lock();
    let keys = [
        "ANGEL_OPENROUTER_PROVIDER_ORDER",
        "ANGEL_OPENROUTER_PROVIDER_ONLY",
        "ANGEL_OPENROUTER_PROVIDER_IGNORE",
        "ANGEL_OPENROUTER_ALLOW_FALLBACKS",
        "ANGEL_OPENROUTER_PROVIDER_SORT",
    ];
    let saved: Vec<(&str, Option<String>)> = keys
        .iter()
        .map(|k| (*k, std::env::var(k).ok()))
        .collect();
    for k in keys {
        unsafe { std::env::remove_var(k) };
    }

    assert!(
        crate::agent::club::openrouter_provider_routing("http://gateway:8080/model/openrouter/v1/responses")
            .is_none(),
        "unset env vars must omit provider routing"
    );

    unsafe {
        std::env::set_var("ANGEL_OPENROUTER_PROVIDER_ORDER", "OpenAI, Azure");
        std::env::set_var("ANGEL_OPENROUTER_PROVIDER_IGNORE", "Amazon Bedrock");
        std::env::set_var("ANGEL_OPENROUTER_ALLOW_FALLBACKS", "true");
    }

    assert!(
        crate::agent::club::openrouter_provider_routing("https://api.openai.com/v1/responses")
            .is_none(),
        "non-OpenRouter endpoints must never receive OpenRouter provider field"
    );
    assert!(
        crate::agent::club::openrouter_provider_routing("https://chatgpt.com/backend-api/codex/responses")
            .is_none(),
        "ChatGPT endpoints must never receive OpenRouter provider field"
    );

    let gw_routing = crate::agent::club::openrouter_provider_routing(
        "http://gateway:8080/model/openrouter/v1/responses",
    )
    .expect("gateway openrouter route must emit provider routing");
    assert_eq!(gw_routing["order"], serde_json::json!(["OpenAI", "Azure"]));
    assert_eq!(gw_routing["ignore"], serde_json::json!(["Amazon Bedrock"]));
    assert_eq!(gw_routing["allow_fallbacks"], serde_json::json!(true));

    let direct_routing = crate::agent::club::openrouter_provider_routing(
        "https://openrouter.ai/api/v1/responses",
    )
    .expect("direct openrouter route must emit provider routing");
    assert_eq!(direct_routing, gw_routing);

    for (k, v) in saved {
        match v {
            Some(val) => unsafe { std::env::set_var(k, val) },
            None => unsafe { std::env::remove_var(k) },
        }
    }
}

#[test]
fn request_wall_secs_allows_inflight_drain_past_hop_margin() {
    let _guard = crate::tests::env_lock();
    let keys = [
        "ANGEL_DEADLINE_EPOCH",
        "ANGEL_DEADLINE_MARGIN_SECS",
        "ANGEL_DEADLINE_DRAIN_FLOOR_SECS",
    ];
    let saved: Vec<(&str, Option<String>)> = keys
        .iter()
        .map(|k| (*k, std::env::var(k).ok()))
        .collect();
    for k in keys {
        unsafe { std::env::remove_var(k) };
    }

    assert_eq!(crate::agent::harness::request_wall_secs_for(0), 0);
    assert_eq!(crate::agent::harness::request_wall_secs_for(120), 120);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    unsafe {
        std::env::set_var("ANGEL_DEADLINE_EPOCH", (now + 240).to_string());
        std::env::set_var("ANGEL_DEADLINE_MARGIN_SECS", "90");
        std::env::set_var("ANGEL_DEADLINE_DRAIN_FLOOR_SECS", "15");
    }
    let hop_budget = crate::agent::harness::configured_turn_deadline_secs_for(true);
    let wall = crate::agent::harness::request_wall_secs_for(hop_budget);
    assert!(
        (145..=151).contains(&hop_budget),
        "hop_budget={hop_budget}"
    );
    assert!(
        (220..=226).contains(&wall),
        "wall={wall} should allow drain past hop_budget={hop_budget}"
    );

    for (k, v) in saved {
        match v {
            Some(val) => unsafe { std::env::set_var(k, val) },
            None => unsafe { std::env::remove_var(k) },
        }
    }
}

#[test]
fn gpt62_codex_knobs_serialize_verbosity_service_tier_image_detail_and_parallel_tools() {
    let _guard = env_lock();
    let dir = std::env::temp_dir().join(format!("codex-62-knobs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _codex_home = crate::tests::TestEnvGuard::set("CODEX_HOME", dir.to_str().unwrap());
    let _v = crate::tests::TestEnvGuard::unset("ANGEL_OPENAI_VERBOSITY");
    let _t = crate::tests::TestEnvGuard::unset("ANGEL_OPENAI_SERVICE_TIER");

    let raw_cache = serde_json::json!({
        "models": [{
            "slug": "gpt-6.2-sol",
            "display_name": "GPT-6.2-Sol",
            "default_reasoning_level": "low",
            "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}, {"effort": "ultra"}],
            "default_reasoning_summary": "none",
            "support_verbosity": true,
            "default_verbosity": "low",
            "supports_image_detail_original": true,
            "service_tiers": [
                {"id": "priority", "name": "Fast"},
                {"id": "ultrafast", "name": "Ultrafast"}
            ],
            "context_window": 500000,
            "visibility": "list",
            "priority": 1
        }]
    })
    .to_string();
    let catalog = model_catalog_from_str(&raw_cache);
    let sol = catalog
        .iter()
        .find(|m| m.slug == "gpt-6.2-sol")
        .expect("gpt-6.2-sol parsed");
    assert_eq!(sol.context_window, Some(500_000));
    assert_eq!(sol.effective_verbosity().as_deref(), Some("low"));
    assert!(sol.supports_image_detail_original);
    assert_eq!(sol.effective_service_tier(), None);

    {
        let _fast = crate::tests::TestEnvGuard::set("ANGEL_OPENAI_SERVICE_TIER", "fast");
        assert_eq!(sol.effective_service_tier().as_deref(), Some("priority"));
    }
    {
        let _uf = crate::tests::TestEnvGuard::set("ANGEL_OPENAI_SERVICE_TIER", "ultrafast");
        assert_eq!(sol.effective_service_tier().as_deref(), Some("ultrafast"));
    }
    {
        let _def = crate::tests::TestEnvGuard::set("ANGEL_OPENAI_SERVICE_TIER", "default");
        assert_eq!(sol.effective_service_tier(), None);
    }

    let tool = ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object", "properties": {}}),
    };
    let club = club_for("gpt-6.2-sol")
        .with_verbosity(sol.effective_verbosity())
        .with_service_tier(Some("fast".into()))
        .with_image_detail_original(sol.supports_image_detail_original)
        .with_reasoning_summary("none")
        .with_prompt_cache_key()
        .with_reasoning_replay(true);
    let msg = ChatMsg::user_with_media(
        "inspect",
        vec![Media::Image {
            mime: "image/png".into(),
            b64: "AAAA".into(),
        }],
    );
    let body = club.build_request(&[msg], std::slice::from_ref(&tool));
    assert_eq!(body["text"]["verbosity"], "low");
    assert_eq!(body["service_tier"], "priority");
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["parallel_tool_calls"], true);
    assert_eq!(body["include"], serde_json::json!(["reasoning.encrypted_content"]));
    assert!(body["prompt_cache_key"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(body.get("reasoning").and_then(|r| r.get("summary")).is_none());
    let img = &body["input"][0]["content"][1];
    assert_eq!(img["type"], "input_image");
    assert_eq!(img["detail"], "original");

    let _ = std::fs::remove_dir_all(dir);
}
