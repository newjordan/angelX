//! Tests for the club module (moved verbatim from club.rs).
use super::*;

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    crate::tests::env_lock()
}

struct ScopedEnv {
    key: &'static str,
    previous: Option<std::ffi::OsString>,
}

impl ScopedEnv {
    fn set(key: &'static str, value: &str) -> Self {
        let previous = std::env::var_os(key);
        unsafe { std::env::set_var(key, value) };
        Self { key, previous }
    }

    fn unset(key: &'static str) -> Self {
        let previous = std::env::var_os(key);
        unsafe { std::env::remove_var(key) };
        Self { key, previous }
    }
}

impl Drop for ScopedEnv {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(value) => unsafe { std::env::set_var(self.key, value) },
            None => unsafe { std::env::remove_var(self.key) },
        }
        if self.key.ends_with("REASONING_EFFORT") || self.key.ends_with("REASONING_DIALECT") {
            resync_reasoning_effort_env_from_env();
        }
        if self.key.ends_with("MAX_TOKENS") {
            resync_max_tokens_env_from_env();
        }
        if self.key.ends_with("PROMPT_CACHE") || self.key.ends_with("PROMPT_CACHE_KEY") {
            resync_prompt_cache_from_env();
        }
        if self.key.contains("ANTHROPIC_CACHE") {
            resync_openrouter_anthropic_cache_from_env();
        }
    }
}

const SOTA_MOA_ENV_KEYS: &[&str] = &[
    "ANGEL_MOA_PREFERENCES",
    "ANGEL_SOTA_MOA_AGG_CLUB",
    "ANGEL_SOTA_MOA_ALLOW_DEGRADED",
    "ANGEL_SOTA_MOA_ALLOW_SINGLE",
    "ANGEL_SOTA_MOA_ALWAYS",
    "ANGEL_SOTA_MOA_CHEAP_LINKS",
    "ANGEL_SOTA_MOA_CITE",
    "ANGEL_SOTA_MOA_COST_PROFILE",
    "ANGEL_SOTA_MOA_DELEGATE",
    "ANGEL_SOTA_MOA_DISSENT_GATE",
    "ANGEL_SOTA_MOA_DRAFT_MAX_CHARS",
    "ANGEL_SOTA_MOA_EXTRA_PROPOSERS",
    "ANGEL_SOTA_MOA_GROK_RESEARCH",
    "ANGEL_SOTA_MOA_HEDGE",
    "ANGEL_SOTA_MOA_JUDGE",
    "ANGEL_SOTA_MOA_JUDGE_CLUB",
    "ANGEL_SOTA_MOA_JUDGE_DIMS",
    "ANGEL_SOTA_MOA_JUDGE_PANEL",
    "ANGEL_SOTA_MOA_KEEP",
    "ANGEL_SOTA_MOA_LAYERS",
    "ANGEL_SOTA_MOA_MAX",
    "ANGEL_SOTA_MOA_MAX_PARALLEL",
    "ANGEL_SOTA_MOA_MAX_TESTS",
    "ANGEL_SOTA_MOA_MAX_WAVES",
    "ANGEL_SOTA_MOA_MAX_WIDTH",
    "ANGEL_SOTA_MOA_MODE",
    "ANGEL_SOTA_MOA_PROPOSE_CLUB",
    "ANGEL_SOTA_MOA_REFLECT",
    "ANGEL_SOTA_MOA_RESEARCH",
    "ANGEL_SOTA_MOA_SAMPLES",
    "ANGEL_SOTA_MOA_SEARCH_URL",
    "ANGEL_SOTA_MOA_STRICT_ROUTES",
    "ANGEL_SOTA_MOA_USE_SWARM_KNOBS",
    "ANGEL_SOTA_MOA_VERIFY",
    "ANGEL_SOTA_MOA_VERIFY_CLUB",
    "ANGEL_SOTA_MOA_VERIFY_GUARD",
    "ANGEL_SOTA_MOA_WIDTH",
];

fn scrub_sota_moa_env() -> Vec<ScopedEnv> {
    SOTA_MOA_ENV_KEYS
        .iter()
        .map(|key| ScopedEnv::unset(key))
        .collect()
}

#[test]
fn repair_tool_args_salvages_malformed_calls() {
    let value = |parsed: ToolArgsParse| match parsed {
        ToolArgsParse::Exact { value, .. } | ToolArgsParse::Repaired { value, .. } => value,
        ToolArgsParse::Unrecoverable { .. } => panic!("expected usable arguments"),
    };
    assert_eq!(
        value(repair_tool_args(r#"{"cmd":"ls"}"#)),
        serde_json::json!({"cmd":"ls"})
    );
    assert_eq!(
        value(repair_tool_args(r#"{"cmd":"ls -la"#)),
        serde_json::json!({"cmd":"ls -la"})
    );
    assert_eq!(
        value(repair_tool_args(r#"{"path":"src","lines":[1,2"#)),
        serde_json::json!({"path":"src","lines":[1,2]})
    );
    assert_eq!(
        value(repair_tool_args(r#"{"a":1,}"#)),
        serde_json::json!({"a":1})
    );
    assert_eq!(
        value(repair_tool_args("```json\n{\"a\":1}\n```")),
        serde_json::json!({"a":1})
    );
    assert!(matches!(
        repair_tool_args(""),
        ToolArgsParse::Exact { value, .. } if value == serde_json::json!({})
    ));
    assert!(matches!(
        repair_tool_args("not json at all"),
        ToolArgsParse::Unrecoverable { length: 15, .. }
    ));
    assert_eq!(
        value(repair_tool_args(r#"{"msg":"a } b"#)),
        serde_json::json!({"msg":"a } b"})
    );
    // Unclosed opening fence (no trailing ```)
    assert_eq!(
        value(repair_tool_args("```json\n{\"path\":\"a.rs\"}")),
        serde_json::json!({"path":"a.rs"})
    );
    // Truncated trailing backslash inside string
    assert_eq!(
        value(repair_tool_args(r#"{"content":"foo\"#)),
        serde_json::json!({"content":"foo"})
    );
    // Extra stray closing brace
    assert_eq!(
        value(repair_tool_args(r#"{"path":"a.rs"}}"#)),
        serde_json::json!({"path":"a.rs"})
    );
    // Raw unescaped newline/tab inside string
    assert_eq!(
        value(repair_tool_args("{\"cmd\":\"echo hi\n\techo bye\"}")),
        serde_json::json!({"cmd":"echo hi\n\techo bye"})
    );
    // Double-encoded JSON string argument payload
    assert_eq!(
        value(repair_tool_args(r#""{\"path\":\"src/lib.rs\"}""#)),
        serde_json::json!({"path":"src/lib.rs"})
    );
    // XML <parameter=k>v</parameter> inside <function=...>
    let xml = extract_prose_tool_calls(
        "<function=read_file><parameter=path>src/main.rs</parameter><parameter=limit>50</parameter></function>",
    );
    assert_eq!(xml.len(), 1);
    assert_eq!(xml[0].name, "read_file");
    assert_eq!(
        xml[0].args,
        serde_json::json!({"path": "src/main.rs", "limit": 50})
    );
    // Scavenged tool call with malformed JSON arguments string
    let offered = vec![ToolDef {
        name: "read_file".into(),
        description: String::new(),
        params: serde_json::json!({}),
    }];
    let scav = scavenge_stranded_tool_calls(
        r#"{"name":"read_file","arguments":"{\"path\":\"a.rs\",}"}"#,
        &offered,
    );
    assert_eq!(scav.len(), 1);
    assert_eq!(scav[0].args, serde_json::json!({"path": "a.rs"}));
}

#[test]
fn extract_prose_tool_calls_recovers_only_explicit_wrappers() {
    let c = extract_prose_tool_calls(
        r#"sure: <tool_call>{"name":"grep","arguments":{"pattern":"x"}}</tool_call>"#,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "grep");
    assert_eq!(c[0].args, serde_json::json!({"pattern":"x"}));

    let c = extract_prose_tool_calls(r#"<tool_call>{"name":"shell","arguments":{"cmd":"ls"#);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[0].args, serde_json::json!({"cmd":"ls"}));

    let c = extract_prose_tool_calls(
        r#"<tool_call>
<name>shell</name>
<args>{"cmd":"cat /workspace/fixture-repo/README.md 2>/dev/null || echo NO_README_FOUND"}</args>
</tool_call>"#,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(
        c[0].args["cmd"],
        "cat /workspace/fixture-repo/README.md 2>/dev/null || echo NO_README_FOUND"
    );

    let c = extract_prose_tool_calls(
        "On it.\n<tool_call name=\"shell\">\n{\"command\": \"pwd && ls -lah\", \"with_approval\": false}\n</tool_call>\nRunning now.",
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[0].args["command"], "pwd && ls -lah");
    assert_eq!(c[0].args["with_approval"], false);

    let c = extract_prose_tool_calls(r#"<tool_call name='shell'>{"cmd":"ls"#);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[0].args, serde_json::json!({"cmd":"ls"}));

    assert!(extract_prose_tool_calls("the <tool_calls> field was empty").is_empty());
    assert!(extract_prose_tool_calls(r#"<tool_call name="">{"cmd":"ls"}</tool_call>"#).is_empty());

    let c = extract_prose_tool_calls(r#"[TOOL_CALLS][{"name":"todo","arguments":{}}]"#);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "todo");

    let c = extract_prose_tool_calls(
        r#"<SHELL>{"cmd": "pwd && ls -la | sed -n '1,80p' && (git status --short 2>/dev/null || true)", "timeout": 10000}Status report:

- Workspace: `/workspace/fixture-repo`"#,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[0].args["timeout"], 10000);
    assert!(
        c[0].args["cmd"]
            .as_str()
            .unwrap()
            .starts_with("pwd && ls -la")
    );

    let c = extract_prose_tool_calls(
        r#"<SHELL>{"cmd":"a"}</SHELL> then <DELEGATE>{"club":"coder","task":"x"#,
    );
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[1].name, "delegate");
    assert_eq!(c[1].args["club"], "coder");

    assert!(extract_prose_tool_calls(r#"<Body>{"a":1}</Body>"#).is_empty());
    assert!(extract_prose_tool_calls(r#"<B>{"a":1}</B>"#).is_empty());
    assert!(extract_prose_tool_calls("replace <TOKEN> with your key").is_empty());
    assert!(extract_prose_tool_calls("use Vec<STRING> where a < b").is_empty());

    assert!(
        extract_prose_tool_calls(
            "Here's the plan: I'll call grep with arguments to find the name."
        )
        .is_empty()
    );
    assert!(extract_prose_tool_calls("").is_empty());
}

fn scavenge_tools() -> Vec<ToolDef> {
    ["shell", "read_file"]
        .into_iter()
        .map(|name| ToolDef {
            name: name.to_string(),
            description: String::new(),
            params: serde_json::json!({"type":"object"}),
        })
        .collect()
}

#[test]
fn scavenge_recovers_a_wrapperless_call_that_names_an_offered_tool() {
    let tools = scavenge_tools();

    let c = scavenge_stranded_tool_calls(
        "I'll check the tree.\n{\"name\": \"shell\", \"arguments\": {\"cmd\": \"ls -la\"}}\nThen I'll read the manifest.",
        &tools,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
    assert_eq!(c[0].args, serde_json::json!({"cmd":"ls -la"}));

    let c = scavenge_stranded_tool_calls(
        "```json\n{\"tool\": \"read_file\", \"parameters\": \"{\\\"path\\\":\\\"Cargo.toml\\\"}\"}\n```",
        &tools,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "read_file");
    assert_eq!(c[0].args, serde_json::json!({"path":"Cargo.toml"}));

    let c = scavenge_stranded_tool_calls(
        r#"{"tool_call":{"name":"shell","arguments":{"cmd":"pwd"}}}"#,
        &tools,
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].name, "shell");
}

#[test]
fn scavenge_refuses_anything_that_is_not_an_exact_call_shape() {
    let tools = scavenge_tools();

    for text in [
        r#"{"name":"shell","arguments":{"cmd":"ls""#,
        r#"{"name":"rm_rf","arguments":{"path":"/"}}"#,
        r#"{"name":"shell","arguments":"ls -la"}"#,
        r#"{"name":"shell","arguments":["ls"]}"#,
        r#"{"name":"shell"}"#,
        "call shell with {\"cmd\": \"ls\"} to list the tree",
        "The `arguments` object is documented above.",
        "",
    ] {
        assert!(
            scavenge_stranded_tool_calls(text, &tools).is_empty(),
            "must stay prose: {text}"
        );
    }

    assert!(
        scavenge_stranded_tool_calls(r#"{"name":"shell","arguments":{"cmd":"ls"}}"#, &[])
            .is_empty()
    );
}

#[test]
fn sota_label_covers_metered_provider_names() {
    for label in [
        "meta",
        "muse-spark-1.3",
        "sota-moa",
        "openai",
        "codex-run",
        "codex",
        "kimi-k3",
        "moonshot",
        "LongCat-2.0",
        "deepseek-v4-pro",
        "cerebras",
        "glm-5.2",
        "glm-5.3",
        "glm-5.3-flash",
        "grok-research",
        "xai",
        "hy",
        "openrouter",
        "tencent/hy3:free",
        "tencent/hy3-preview:free",
        "openrouter/free",
        "poolside/laguna-s-2.1:free",
        "cohere/north-mini-code:free",
        "z-ai/glm-5.2:free",
        "stealth/ox-alpha",
        "thinkingmachines/inkling:free",
        "thinkingmachines/inkling-small:free",
        "longcat",
        "daybreak",
        "anthropic",
        "claude-opus-5-5",
        "claude-sonnet-5-5",
    ] {
        assert!(is_sota_label(label), "{label} should be treated as SOTA");
    }
    assert!(!is_sota_label("practice"));
    assert!(!is_sota_label("atlas"));
    assert!(!is_sota_label("claude-local"));
    assert!(!is_sota_label("qwopus-coder"));
    assert!(
        !is_sota_label("qwen3.6-27b-mtp-pi-tune"),
        "local Qwen checkpoints must stay local-eligible"
    );
}

#[test]
fn sota_label_match_does_not_allocate_a_lowercase_copy() {
    let src = include_str!("../../../cockpit/src/agent/club/mod.rs");
    let start = src
        .find("pub(crate) fn is_sota_label")
        .expect("is_sota_label present");
    let body = &src[start..];
    let end = body
        .find("\npub(crate) fn")
        .or_else(|| body.find("\n/// "))
        .unwrap_or(body.len().min(1200));
    let body = &body[..end];
    assert!(
        !body.contains("to_ascii_lowercase"),
        "Agent bay meters ask this every frame:\n{body}"
    );
}

#[test]
fn wrapper_labels_match_without_a_lowercase_copy() {
    assert!(is_logical_wrapper_label("SOTA-MOA"));
    assert!(is_logical_wrapper_label("local-moa"));
    assert!(!is_logical_wrapper_label("spark"));
    let src = include_str!("../../../cockpit/src/agent/club/mod.rs");
    let name = "pub(crate) fn is_logical_wrapper_label";
    let start = src.find(name).expect(name);
    let body = &src[start..start.saturating_add(500)];
    assert!(
        !body.contains("to_ascii_lowercase"),
        "{name} is on the tab-strip draw path:\n{body}"
    );
}

#[test]
fn openrouter_sota_link_defaults_to_breadth_route() {
    const ROUTE: &str = "stealth/union-alpha";
    let _g = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "openrouter");
    unsafe { std::env::remove_var("ANGEL_OPENROUTER_URL") };
    unsafe { std::env::remove_var("OPENROUTER_BASE_URL") };
    unsafe { std::env::remove_var("ANGEL_OPENROUTER_MODEL") };
    unsafe { std::env::remove_var("OPENROUTER_MODEL") };
    unsafe { std::env::remove_var("ANGEL_OPENROUTER_KEY") };
    unsafe { std::env::remove_var("OPENROUTER_API_KEY") };

    assert!(
        optional_sota_http_club(
            "openrouter",
            ROUTE,
            &["ANGEL_OPENROUTER_URL", "OPENROUTER_BASE_URL"],
            "https://openrouter.ai/api/v1",
            &["ANGEL_OPENROUTER_MODEL", "OPENROUTER_MODEL"],
            Some(ROUTE),
            &["ANGEL_OPENROUTER_KEY", "OPENROUTER_API_KEY"],
        )
        .is_none()
    );

    unsafe { std::env::set_var("OPENROUTER_API_KEY", "test-key") };
    let (_, club, _) = optional_sota_http_club(
        "openrouter",
        ROUTE,
        &["ANGEL_OPENROUTER_URL", "OPENROUTER_BASE_URL"],
        "https://openrouter.ai/api/v1",
        &["ANGEL_OPENROUTER_MODEL", "OPENROUTER_MODEL"],
        Some(ROUTE),
        &["ANGEL_OPENROUTER_KEY", "OPENROUTER_API_KEY"],
    )
    .expect("key plus default model builds OpenRouter club");
    assert_eq!(club.label(), ROUTE);
    assert!(is_sota_label(ROUTE));
    assert_eq!(static_model_window(ROUTE), Some((262_144, false)));
    assert_eq!(resolve_openrouter_model_alias("tencent/hy3:free"), ROUTE);
    assert_eq!(resolve_openrouter_model_alias("union alpha"), ROUTE);
    assert_eq!(resolve_openrouter_model_alias("union-alpha"), ROUTE);
    assert_eq!(
        static_model_window("tencent/hy3:free"),
        Some((262_000, true))
    );
    assert_eq!(
        static_model_window("tencent/hy3-preview:free"),
        Some((262_000, true))
    );
    assert_eq!(
        static_model_window("openrouter/free"),
        Some((200_000, false))
    );
    assert_eq!(
        static_model_window("stealth/ox-alpha"),
        Some((1_000_000, false))
    );
    assert_eq!(
        static_model_window("thinkingmachines/inkling:free"),
        Some((1_000_000, false))
    );
    assert_eq!(
        static_model_window("thinkingmachines/inkling-small:free"),
        Some((1_000_000, false))
    );
    let body = HttpClub::new(
        "openrouter",
        "https://openrouter.ai/api/v1",
        ROUTE,
        Some("test-key".to_string()),
    )
    .build_body(&[ChatMsg::user("hi")], &[], false)
    .expect("OpenRouter default request body builds");
    assert_eq!(body.get("model").and_then(|v| v.as_str()), Some(ROUTE));

    unsafe { std::env::remove_var("OPENROUTER_API_KEY") };
}

#[test]
fn openrouter_requires_explicit_provider_and_model_without_a_free_catalog() {
    let _guard = env_lock();
    let _disabled = ScopedEnv::unset("ANGEL_API_CLUBS");
    let _key = ScopedEnv::set("OPENROUTER_API_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_OPENROUTER_MODEL");
    let _fallback_model = ScopedEnv::unset("OPENROUTER_MODEL");

    assert!(!openrouter_configured());
    assert!(optional_openrouter_http_clubs().is_empty());
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "openrouter");
    assert!(!openrouter_configured(), "a model pin is also required");
    assert!(optional_openrouter_http_clubs().is_empty());

    let _pin = ScopedEnv::set("ANGEL_OPENROUTER_MODEL", "operator/pinned-model");
    assert!(openrouter_configured());
    let pinned = optional_openrouter_http_clubs();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].0, "openrouter");
    assert_eq!(
        pinned[0].1.model_identity().as_deref(),
        Some("operator/pinned-model")
    );
}

#[test]
fn api_club_policy_defaults_to_credentials_and_supports_explicit_scopes() {
    let _guard = env_lock();
    let _disabled = ScopedEnv::unset("ANGEL_API_CLUBS");
    let _key = ScopedEnv::set("TEST_CLUB_POLICY_KEY", "test-key");
    let build = |alias| {
        optional_sota_http_club(
            alias,
            alias,
            &[],
            "http://127.0.0.1:1/v1",
            &[],
            Some("test-model"),
            &["TEST_CLUB_POLICY_KEY"],
        )
    };
    assert!(build("meta").is_some());
    let _disabled_choice = ScopedEnv::set("ANGEL_API_CLUBS", "");
    assert!(build("meta").is_none());
    let _none_choice = ScopedEnv::set("ANGEL_API_CLUBS", "none");
    assert!(build("meta").is_none());
    let _wildcard = ScopedEnv::set("ANGEL_API_CLUBS", "*");
    assert!(build("meta").is_some());
    let _all = ScopedEnv::set("ANGEL_API_CLUBS", "all");
    assert!(build("meta").is_some());
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", " glm , deepseek ");
    assert!(build("glm").is_some());
    assert!(build("glm-5.3-flash").is_some());
    assert!(build("deepseek-flash").is_some());
    assert!(build("grok-api").is_none());
    assert!(build("openai-api").is_none());
    assert!(build("meta").is_none());
    let _grok = ScopedEnv::set("ANGEL_API_CLUBS", "grok");
    assert!(build("grok-api").is_some());
    let _openai = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    assert!(build("openai-api").is_some());
}

#[test]
fn openai_api_route_is_separate_and_builds_chat_completions_request() {
    let _guard = env_lock();
    let _cave = ScopedEnv::set("ANGEL_SOTA_CAVEMAN", "0");
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "test-key");
    let _model_absent = ScopedEnv::unset("ANGEL_OPENAI_API_MODEL");
    let _model_fallback_absent = ScopedEnv::unset("OPENAI_MODEL");
    assert!(optional_openai_api_http_club().is_none());
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-test");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", "http://127.0.0.1:1/v1");
    let (alias, club, _) = optional_openai_api_http_club().expect("API key route configured");
    assert_eq!(alias, "openai-api");
    assert_eq!(club.label(), "openai-api");
    assert_eq!(club.model_identity().as_deref(), Some("gpt-test"));
    let body = HttpClub::new(
        "openai-api",
        "http://127.0.0.1:1/v1",
        "gpt-test",
        Some("test-key".to_string()),
    )
    .build_body(&[ChatMsg::user("offline test")], &[], false)
    .expect("OpenAI-compatible chat body builds");
    assert_eq!(body["model"], "gpt-test");
    assert_eq!(body["messages"][0]["role"], "user");
}

#[test]
fn meta_route_serves_muse_spark_from_the_meta_model_api() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "meta");
    let _key = ScopedEnv::unset("ANGEL_META_KEY");
    let _fallback_key = ScopedEnv::unset("META_API_KEY");
    let _url = ScopedEnv::unset("ANGEL_META_URL");
    let _model = ScopedEnv::unset("ANGEL_META_MODEL");
    assert!(optional_meta_http_club().is_none(), "no key, no seat");

    let _fallback_key = ScopedEnv::set("META_API_KEY", "test-key");
    let (alias, club, _) = optional_meta_http_club().expect("META_API_KEY configures the seat");
    assert_eq!(alias, "meta");
    assert_eq!(club.label(), "muse-spark-1.3");
    assert_eq!(club.model_identity().as_deref(), Some("muse-spark-1.3"));
    assert!(is_sota_label(&alias) && is_sota_label(club.label()));

    let _pinned = ScopedEnv::set("ANGEL_META_MODEL", "muse-spark-1.3-contributor");
    let (_, club, _) = optional_meta_http_club().expect("pinned model");
    assert_eq!(
        club.label(),
        "muse-spark-1.3-contributor",
        "the seat shows the model it sends"
    );

    let _other = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
    assert!(
        optional_meta_http_club().is_none(),
        "the allowlist omits meta"
    );
}

#[test]
fn carbon_seats_gemini_4_carbon_from_the_gemini_key() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "carbon");
    let _angel_key = ScopedEnv::unset("ANGEL_CARBON_KEY");
    let _key = ScopedEnv::set("GEMINI_API_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_CARBON_MODEL");
    let _url = ScopedEnv::unset("ANGEL_CARBON_URL");
    let (alias, club, _) = optional_carbon_http_club().expect("carbon seated");
    assert_eq!(alias, "carbon");
    assert_eq!(club.model_identity().as_deref(), Some("gemini-4-carbon"));
    assert!(is_sota_label("carbon"));
    assert!(is_sota_label("gemini-4-carbon"));
    assert!(!is_sota_label("gemma-4-31b-it"));

    let _pinned = ScopedEnv::set("ANGEL_CARBON_MODEL", "gemini-4-argon");
    let (_, club, _) = optional_carbon_http_club().expect("pinned seat");
    assert_eq!(club.model_identity().as_deref(), Some("gemini-4-argon"));

    let _other = ScopedEnv::set("ANGEL_API_CLUBS", "deepseek");
    assert!(optional_carbon_http_club().is_none(), "allowlist excludes carbon");
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "carbon");
    let _nokey = ScopedEnv::unset("GEMINI_API_KEY");
    assert!(optional_carbon_http_club().is_none(), "no key, no seat");
}

#[test]
fn gemini_4_seats_carbon_hydrogen_and_neon_from_the_gemini_key() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "carbon");
    let _angel_key = ScopedEnv::unset("ANGEL_CARBON_KEY");
    let _key = ScopedEnv::set("GEMINI_API_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_CARBON_MODEL");
    let _url = ScopedEnv::unset("ANGEL_CARBON_URL");

    for model in ["gemini-4-carbon", "gemini-4-hydrogen", "gemini-4-neon"] {
        assert_eq!(static_model_window(model), Some((1_048_576, false)));
    }

    let links = optional_carbon_http_clubs();
    let routes = links
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        routes,
        vec![
            ("carbon", "gemini-4-carbon".to_string()),
            ("gemini-4-hydrogen", "gemini-4-hydrogen".to_string()),
            ("gemini-4-neon", "gemini-4-neon".to_string()),
        ]
    );
    for (_, club, _) in &links {
        assert_eq!(club.env_namespace(), Some("CARBON"));
        assert!(is_sota_label(club.label()));
    }

    let mut meta = Vec::new();
    let mut agents = vec![direct_sota_agent(0, &links, &mut meta)];
    assert!(
        meta.is_empty(),
        "Gemini 4 seats are chosen by name, never auto-elected"
    );
    assert_eq!(resolve_driver(&mut agents, "carbon"), Some(0));
    assert_eq!(agents[0].active, 0);
    assert_eq!(resolve_driver(&mut agents, "gemini-4-carbon"), Some(0));
    assert_eq!(agents[0].active, 0);
    assert_eq!(resolve_driver(&mut agents, "hydrogen"), Some(0));
    assert_eq!(agents[0].active, 1);
    assert_eq!(agents[0].slots[1].club.label(), "gemini-4-hydrogen");
    assert_eq!(resolve_driver(&mut agents, "neon"), Some(0));
    assert_eq!(agents[0].active, 2);
    assert_eq!(agents[0].slots[2].club.label(), "gemini-4-neon");
    assert_eq!(resolve_driver(&mut agents, "Gemini 4 Neon"), Some(0));
    assert_eq!(agents[0].active, 2);

    // Pinning ANGEL_CARBON_MODEL to neon deduplicates the neon sibling.
    let _pinned = ScopedEnv::set("ANGEL_CARBON_MODEL", "gemini-4-neon");
    let pinned = optional_carbon_http_clubs();
    let pinned_routes = pinned
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        pinned_routes,
        vec![
            ("carbon", "gemini-4-neon".to_string()),
            ("gemini-4-carbon", "gemini-4-carbon".to_string()),
            ("gemini-4-hydrogen", "gemini-4-hydrogen".to_string()),
        ]
    );
    let mut pinned_agents = vec![direct_sota_agent(0, &pinned, &mut Vec::new())];
    assert_eq!(resolve_driver(&mut pinned_agents, "neon"), Some(0));
    assert_eq!(pinned_agents[0].active, 0);
    assert_eq!(resolve_driver(&mut pinned_agents, "gemini-4-carbon"), Some(0));
    assert_eq!(pinned_agents[0].active, 1);
    drop(_pinned);

    // `ANGEL_API_CLUBS=gemini` enables the same Gemini 4 family.
    let _gemini_scope = ScopedEnv::set("ANGEL_API_CLUBS", "gemini");
    assert_eq!(optional_carbon_http_clubs().len(), 3);
    drop(_gemini_scope);

    // Excluded when allowlist omits both carbon and gemini.
    let _other = ScopedEnv::set("ANGEL_API_CLUBS", "deepseek");
    assert!(optional_carbon_http_clubs().is_empty());
    drop(_other);

    // All three Gemini aliases stay outside MoA.
    assert!(is_gemini_seat_alias("carbon"));
    assert!(is_gemini_seat_alias("gemini-4-carbon"));
    assert!(is_gemini_seat_alias("gemini-4-hydrogen"));
    assert!(is_gemini_seat_alias("gemini-4-neon"));
    assert!(!is_gemini_seat_alias("deepseek"));
}

#[test]
fn stream_keeps_a_tool_calls_extra_content() {
    let mut acc = StreamAccumulator::default();
    let sig = serde_json::json!({ "google": { "thought_signature": "c2ln" } });
    let _ = acc.apply_chunk(&serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [{
            "index": 0, "id": "call_1", "type": "function",
            "function": { "name": "echo", "arguments": "{\"text\":\"hi\"}" },
            "extra_content": sig.clone()
        }] } }]
    }));
    let _ = acc.apply_chunk(&serde_json::json!({
        "choices": [{ "delta": { "tool_calls": [{ "index": 0 }] } }]
    }));
    assert_eq!(acc.tool_call_extras(), vec![("call_1".to_string(), sig)]);
}

#[test]
fn carbon_replays_gemini_thought_signatures_on_tool_calls() {
    let club = HttpClub::new("carbon", "http://127.0.0.1:9/v1", "gemini-4-carbon", None)
        .with_gemini_thought_signatures();
    let sig = serde_json::json!({ "google": { "thought_signature": "c2ln" } });
    club.remember_gemini_signatures(vec![("call_seen".to_string(), sig.clone())]);
    let call = |id: &str| ToolCall {
        id: id.to_string(),
        name: "echo".to_string(),
        args: serde_json::json!({ "text": "hi" }),
    };
    let messages = vec![
        ChatMsg::user("echo hi twice"),
        ChatMsg::assistant_calls(vec![call("call_seen"), call("call_resumed")]),
        ChatMsg::tool("call_seen", "hi"),
        ChatMsg::tool("call_resumed", "hi"),
    ];
    let body = club.build_body_with_effort(&messages, &[], false, None).unwrap();
    let calls = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| m["tool_calls"].as_array())
        .expect("assistant tool calls on the wire");
    assert_eq!(calls[0]["extra_content"], sig);
    assert_eq!(
        calls[1]["extra_content"]["google"]["thought_signature"],
        GEMINI_SKIP_SIGNATURE
    );

    let generic = HttpClub::new("generic", "http://127.0.0.1:9/v1", "some-model", None);
    let body = generic.build_body_with_effort(&messages, &[], false, None).unwrap();
    assert!(!body.to_string().contains("extra_content"));
}

#[test]
fn meta_clubs_seat_muse_wonder_beside_the_configured_seat() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "meta");
    let _key = ScopedEnv::set("ANGEL_META_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_META_MODEL");
    let _api = ScopedEnv::unset("ANGEL_META_API");
    let links = optional_meta_http_clubs();
    let seats: Vec<_> = links
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity()))
        .collect();
    assert_eq!(
        seats,
        vec![
            ("meta", Some("muse-spark-1.3".to_string())),
            ("muse-wonder-1.0", Some("muse-wonder-1.0".to_string())),
        ]
    );
    assert!(is_sota_label("muse-wonder-1.0"));

    let _pinned = ScopedEnv::set("ANGEL_META_MODEL", "muse-wonder-1.0");
    assert_eq!(optional_meta_http_clubs().len(), 1, "pinned seat is not duplicated");

    let _chat = ScopedEnv::set("ANGEL_META_API", "chat");
    let _unpin = ScopedEnv::unset("ANGEL_META_MODEL");
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "meta,muse-wonder-1.0");
    assert_eq!(optional_meta_http_clubs().len(), 2, "chat route seats both");
}

#[test]
fn meta_route_takes_its_effort_and_can_fall_back_to_chat_completions() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "meta");
    let _key = ScopedEnv::set("ANGEL_META_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_META_MODEL");
    let _api = ScopedEnv::unset("ANGEL_META_API");

    let _effort = ScopedEnv::set("ANGEL_META_REASONING_EFFORT", "LOW");
    let (_, club, _) = optional_meta_http_club().expect("responses seat");
    assert_eq!(club.label(), "muse-spark-1.3");
    assert_eq!(club.reasoning_effort().as_deref(), Some("low"));

    let _none = ScopedEnv::set("ANGEL_META_REASONING_EFFORT", "none");
    let (_, club, _) = optional_meta_http_club().expect("responses seat");
    assert_eq!(
        club.reasoning_effort().as_deref(),
        Some("minimal"),
        "Muse rejects `none`; the calibrated effort stands"
    );
    let _unset = ScopedEnv::unset("ANGEL_META_REASONING_EFFORT");
    let (_, club, _) = optional_meta_http_club().expect("responses seat");
    assert_eq!(club.reasoning_effort().as_deref(), Some("minimal"));

    let _chat = ScopedEnv::set("ANGEL_META_API", "chat");
    let (alias, club, _) = optional_meta_http_club().expect("chat completions seat");
    assert_eq!(alias, "meta");
    assert_eq!(club.label(), "muse-spark-1.3");
}

#[test]
fn openai_api_route_sends_auth_tools_and_propagates_tool_calls() {
    use std::io::Write;
    use std::net::TcpListener;

    let _guard = env_lock();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let request = read_http_request(&mut socket);
        assert!(
            request.contains("Authorization: Bearer test-key"),
            "{request}"
        );
        let body = request
            .split_once("\r\n\r\n")
            .map(|(_, body)| serde_json::from_str::<serde_json::Value>(body).unwrap())
            .expect("chat-completions request body");
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["tools"][0]["function"]["name"], "shell");
        assert_eq!(body["tools"][0]["function"]["parameters"]["type"], "object");
        let response = serde_json::json!({"choices":[{"message":{
            "role":"assistant", "tool_calls":[{"id":"call-1","type":"function",
                "function":{"name":"shell","arguments":"{\"cmd\":\"pwd\"}"}}]
        },"finish_reason":"tool_calls"}]})
        .to_string();
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        );
        socket.write_all(wire.as_bytes()).unwrap();
    });

    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "test-key");
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-test");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", &format!("http://{addr}/v1"));
    let (_, club, _) = optional_openai_api_http_club().expect("configured API route");
    let tools = [ToolDef {
        name: "shell".to_string(),
        description: "Run a command".to_string(),
        params: serde_json::json!({"type":"object","properties":{"cmd":{"type":"string"}}}),
    }];
    let reply = club
        .chat(&[ChatMsg::user("inspect")], &tools)
        .expect("offline OpenAI-compatible fixture response");
    server.join().unwrap();
    match reply {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "call-1");
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args["cmd"], "pwd");
        }
        other => panic!("expected propagated tool call, got {other:?}"),
    }
}

#[test]
fn kimi_sota_link_defaults_to_moonshot_k3() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "kimi");
    for key in [
        "ANGEL_KIMI_KEY",
        "KIMI_API_KEY",
        "MOONSHOT_API_KEY",
        "ANGEL_KIMI_URL",
        "KIMI_API_URL",
        "MOONSHOT_API_URL",
        "ANGEL_KIMI_MODEL",
        "KIMI_MODEL",
        "MOONSHOT_MODEL",
    ] {
        unsafe { std::env::remove_var(key) };
    }
    assert!(
        optional_sota_http_club(
            "kimi",
            "kimi-k3",
            &["ANGEL_KIMI_URL", "KIMI_API_URL", "MOONSHOT_API_URL"],
            "https://api.moonshot.ai/v1",
            &["ANGEL_KIMI_MODEL", "KIMI_MODEL", "MOONSHOT_MODEL"],
            Some("kimi-k3"),
            &["ANGEL_KIMI_KEY", "KIMI_API_KEY", "MOONSHOT_API_KEY"],
        )
        .is_none()
    );

    unsafe { std::env::set_var("MOONSHOT_API_KEY", "test-key") };
    let (alias, club, _) = optional_sota_http_club(
        "kimi",
        "kimi-k3",
        &["ANGEL_KIMI_URL", "KIMI_API_URL", "MOONSHOT_API_URL"],
        "https://api.moonshot.ai/v1",
        &["ANGEL_KIMI_MODEL", "KIMI_MODEL", "MOONSHOT_MODEL"],
        Some("kimi-k3"),
        &["ANGEL_KIMI_KEY", "KIMI_API_KEY", "MOONSHOT_API_KEY"],
    )
    .expect("Moonshot key should configure the default Kimi link");
    assert_eq!(alias, "kimi");
    assert_eq!(club.label(), "kimi-k3");
    assert_eq!(static_model_window("kimi-k3"), Some((1_048_576, true)));
    assert_eq!(static_model_window("k3"), Some((1_048_576, true)));
    assert_eq!(static_model_window("k3-256k"), Some((262_144, true)));
    assert_eq!(
        static_model_window("kimi-for-coding"),
        Some((262_144, true))
    );
    assert_eq!(
        static_model_window("kimi-for-coding-highspeed"),
        Some((262_144, true))
    );
    assert_eq!(static_model_window("qwen3.7-plus"), Some((1_000_000, true)));
    assert_eq!(
        static_model_window("qwen3-coder-next"),
        Some((1_000_000, true))
    );
    assert_eq!(static_model_window("qwen3.8-27b"), Some((262_144, true)));
    unsafe { std::env::remove_var("MOONSHOT_API_KEY") };
}

#[test]
fn deepseek_v4_catalog_migrates_retired_ids_before_the_wire() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_DEEPSEEK_REASONING_DIALECT");
    let _effort = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    assert_eq!(
        DEEPSEEK_API_MODEL_OPTIONS,
        &["deepseek-v4-pro", "deepseek-flash"]
    );
    assert_eq!(
        resolve_deepseek_model_alias("deepseek-v4-pro"),
        "deepseek-v4-pro"
    );
    assert_eq!(
        resolve_deepseek_model_alias("deepseek-flash"),
        "deepseek-flash"
    );
    for retired in [
        "deepseek-chat",
        "deepseek-reasoner",
        "deepseek-v4-flash",
        "deepseek-v4-flash-vision-exp",
    ] {
        let canonical = resolve_deepseek_model_alias(retired);
        assert_eq!(canonical, "deepseek-flash");
        let body = HttpClub::new("deepseek", "https://api.deepseek.com/v1", canonical, None)
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .expect("canonical DeepSeek request body");
        assert_eq!(body["model"], serde_json::json!("deepseek-flash"));
    }
    assert_eq!(
        resolve_deepseek_model_alias("deepseek-v4-flash-local"),
        "deepseek-v4-flash-local",
        "a locally served V4 checkpoint is not the cloud V4.1 Flash"
    );
    assert_eq!(
        resolve_deepseek_model_alias("private/deepseek-next"),
        "private/deepseek-next",
        "unknown explicit gateway ids remain forward-compatible"
    );
    for model in [
        "deepseek-v4-pro",
        "deepseek-flash",
        "deepseek-v4-flash",
        "deepseek-v4-flash-vision-exp",
    ] {
        assert_eq!(
            static_model_window(model),
            Some((1_000_000, true)),
            "{model}"
        );
    }
    assert_eq!(static_model_window("deepseek-v4-flash-local"), None);
    assert_eq!(
        static_model_input_modalities("deepseek-flash"),
        Some(&["text", "image"][..])
    );
    assert_eq!(
        static_model_input_modalities("deepseek-v4-pro"),
        Some(&["text"][..])
    );
    assert_eq!(
        static_model_input_modalities("deepseek-v4-flash-local"),
        None
    );
    let pro = HttpClub::new(
        "deepseek",
        "https://api.deepseek.com/v1",
        "deepseek-v4-pro",
        None,
    );
    assert_eq!(pro.reasoning_levels(), vec!["none", "low", "high", "max"]);
    assert!(pro.set_reasoning_effort("xhigh").is_none());
    assert!(pro.set_reasoning_effort("minimal").is_none());
    assert_eq!(pro.set_reasoning_effort("low").as_deref(), Some("low"));
    assert_eq!(pro.set_reasoning_effort("MAX").as_deref(), Some("max"));
    let body = pro
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("DeepSeek V4 max-effort request body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("max"));
    assert_eq!(body["thinking"]["type"], "enabled");
    assert_eq!(body["max_tokens"], serde_json::json!(256_000));
}

#[test]
fn deepseek_thinking_control_encodes_the_live_provider_surface() {
    let _guard = env_lock();
    let _effort = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _pin = ScopedEnv::unset("ANGEL_DEEPSEEK_FLASH_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "deepseek-flash",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        None,
    );
    assert_eq!(club.reasoning_levels(), vec!["none", "low", "high", "max"]);
    for (requested, expected) in [("low", "low"), ("HIGH", "high"), ("max", "max")] {
        assert_eq!(
            club.set_reasoning_effort(requested).as_deref(),
            Some(expected),
            "{requested}"
        );
        let body = club
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .expect("DeepSeek body");
        assert_eq!(body["thinking"]["type"], "enabled", "{requested}");
        assert_eq!(
            body["reasoning_effort"],
            serde_json::json!(expected),
            "{requested}"
        );
        assert_eq!(
            body["max_tokens"],
            serde_json::json!(256_000),
            "{requested}"
        );
    }
    assert_eq!(club.set_reasoning_effort("none").as_deref(), Some("none"));
    let off = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("DeepSeek body");
    assert_eq!(off["thinking"]["type"], "disabled");
    assert!(
        off.get("reasoning_effort").is_none(),
        "`none` is a thinking toggle, not a reasoning_effort rung"
    );
    assert_eq!(off["max_tokens"], serde_json::json!(256_000));
    let plain = HttpClub::new(
        "deepseek-flash",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        None,
    );
    let unpinned = plain
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("DeepSeek body");
    assert!(unpinned.get("thinking").is_none());
    assert!(unpinned.get("reasoning_effort").is_none());
    assert_eq!(unpinned["max_tokens"], serde_json::json!(256_000));
}

#[test]
fn the_provider_wide_deepseek_effort_knob_reaches_the_seat() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _seat = ScopedEnv::unset("ANGEL_DEEPSEEK_FLASH_REASONING_EFFORT");
    let _provider = ScopedEnv::set("ANGEL_DEEPSEEK_REASONING_EFFORT", "low");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "deepseek-flash",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        None,
    )
    .with_provider_contract(ProviderContract::DeepSeek);
    let body = club.build_body(&[ChatMsg::user("hi")], &[], false).unwrap();
    assert_eq!(body["reasoning_effort"], "low");
    {
        let _pin = ScopedEnv::set("ANGEL_DEEPSEEK_FLASH_REASONING_EFFORT", "max");
        resync_reasoning_effort_env_from_env();
        let fresh = HttpClub::new(
            "deepseek-flash",
            "https://api.deepseek.com/v1",
            "deepseek-flash",
            None,
        )
        .with_provider_contract(ProviderContract::DeepSeek);
        let body = fresh
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .unwrap();
        assert_eq!(body["reasoning_effort"], "max", "the seat's own knob wins");
    }
    resync_reasoning_effort_env_from_env();
}

#[test]
fn configured_deepseek_seat_keeps_its_provider_contract_behind_a_forwarder() {
    fn reasoning_on_wire(body: &serde_json::Value) -> Option<String> {
        body["messages"]
            .as_array()?
            .iter()
            .find(|message| message["role"] == "assistant")
            .and_then(|message| message["reasoning_content"].as_str())
            .map(str::to_string)
    }
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "deepseek");
    let _key = ScopedEnv::set("ANGEL_DEEPSEEK_KEY", "test-key");
    let _pin = ScopedEnv::unset("ANGEL_DEEPSEEK_FLASH_MODEL");
    let _pin_alt = ScopedEnv::unset("DEEPSEEK_FLASH_MODEL");
    let _url = ScopedEnv::set("ANGEL_DEEPSEEK_URL", "http://127.0.0.1:8799/v4");
    let (alias, club, _) = optional_sota_http_club(
        "deepseek-flash",
        "deepseek-flash",
        &["ANGEL_DEEPSEEK_URL"],
        "https://api.deepseek.com/v1",
        &["ANGEL_DEEPSEEK_FLASH_MODEL", "DEEPSEEK_FLASH_MODEL"],
        Some("deepseek-flash"),
        &["ANGEL_DEEPSEEK_KEY", "DEEPSEEK_API_KEY"],
    )
    .expect("configured DeepSeek Flash seat");
    assert_eq!(alias, "deepseek-flash");
    assert_eq!(club.label(), "deepseek-flash");
    assert_eq!(club.model_identity().as_deref(), Some("deepseek-flash"));
    assert_eq!(
        club.route_metadata().input_modalities,
        ["text", "image"],
        "the configured route keeps the provider's declared capability"
    );
    assert_eq!(club.reasoning_levels(), vec!["none", "low", "high", "max"]);

    let calls = vec![ToolCall {
        id: "angel_call_1_0".to_string(),
        name: "read".to_string(),
        args: serde_json::json!({"path": "src/main.rs"}),
    }];
    let assistant = ChatMsg::assistant_calls_with_reasoning(
        calls.clone(),
        Some("tool-round-private-reasoning".to_string()),
    );
    let history = [
        ChatMsg::user("inspect"),
        assistant,
        ChatMsg::tool(&calls[0].id, "source"),
    ];
    let body_club = HttpClub::new(
        "deepseek-flash",
        "http://127.0.0.1:8799/v4",
        "deepseek-flash",
        None,
    )
    .with_provider_contract(ProviderContract::DeepSeek);
    let replayed = body_club
        .build_body(&history, &[], false)
        .expect("seat body");
    assert_eq!(
        reasoning_on_wire(&replayed).as_deref(),
        Some("tool-round-private-reasoning"),
        "the configured DeepSeek route replays its own opaque state"
    );
    let foreign = HttpClub::new(
        "deepseek-flash",
        "https://gateway.example/v1",
        "deepseek-flash",
        None,
    );
    assert!(
        foreign.route_metadata().input_modalities.is_empty(),
        "an unnamed gateway declares nothing instead of the cloud model's capability"
    );
    assert_eq!(
        reasoning_on_wire(&foreign.build_body(&history, &[], false).unwrap()),
        None
    );
    let mismatched = HttpClub::new(
        "deepseek-flash",
        "https://api.deepseek.com/v1",
        "deepseek-r1-distill-32b",
        None,
    );
    assert_eq!(
        reasoning_on_wire(&mismatched.build_body(&history, &[], false).unwrap()),
        None
    );
}

#[test]
fn local_deepseek_serve_reusing_a_provider_id_is_not_the_provider() {
    let _guard = env_lock();
    let local = HttpClub::new(
        "dsflash",
        "http://127.0.0.1:18888/v1",
        "deepseek-v4-flash",
        None,
    );
    assert!(local.route_metadata().input_modalities.is_empty());
    assert_eq!(local.reasoning_levels(), vec!["none", "low", "high", "max"]);
    assert_eq!(local.set_reasoning_effort("none").as_deref(), Some("none"));
    let body = local
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("local body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("none"));
    assert!(
        body.get("thinking").is_none(),
        "the provider's thinking toggle belongs to the provider's route only"
    );
}

#[test]
fn deepseek_sota_builder_canonicalizes_legacy_env_model_without_network() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "deepseek");
    let _key = ScopedEnv::set("ANGEL_DEEPSEEK_KEY", "test-key");
    let _model = ScopedEnv::set("ANGEL_DEEPSEEK_MODEL", "deepseek-chat");
    let (_, club, _) = optional_sota_http_club(
        "deepseek",
        "deepseek-v4-pro",
        &["ANGEL_DEEPSEEK_URL"],
        "https://api.deepseek.com/v1",
        &["ANGEL_DEEPSEEK_MODEL", "DEEPSEEK_MODEL"],
        Some("deepseek-v4-pro"),
        &["ANGEL_DEEPSEEK_KEY", "DEEPSEEK_API_KEY"],
    )
    .expect("configured DeepSeek seat");
    assert_eq!(club.model_identity().as_deref(), Some("deepseek-flash"));
    assert_eq!(club.label(), "deepseek-flash");
}

#[test]
fn grok_46_http_metadata_and_xhigh_are_model_scoped() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _grok = ScopedEnv::unset("ANGEL_GROK_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    assert_eq!(static_model_window("grok-4.7"), Some((500_000, false)));
    assert_eq!(static_model_window("grok-4.6"), Some((500_000, false)));

    let current = HttpClub::new("grok", "https://api.x.ai/v1", "grok-4.7", None);
    assert_eq!(
        current.reasoning_levels(),
        vec!["low", "medium", "high", "xhigh"]
    );
    assert_eq!(
        current.set_reasoning_effort("XHIGH").as_deref(),
        Some("xhigh")
    );
    let body = current
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("Grok 4.7 request body");
    assert_eq!(body["model"], serde_json::json!("grok-4.7"));
    assert_eq!(body["reasoning_effort"], serde_json::json!("xhigh"));

    let previous = HttpClub::new("grok-46", "https://api.x.ai/v1", "grok-4.6", None);
    assert_eq!(
        previous.reasoning_levels(),
        vec!["low", "medium", "high", "xhigh"]
    );
    assert_eq!(
        previous.set_reasoning_effort("XHIGH").as_deref(),
        Some("xhigh")
    );
    let body = previous
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("Grok 4.6 request body");
    assert_eq!(body["model"], serde_json::json!("grok-4.6"));
    assert_eq!(body["reasoning_effort"], serde_json::json!("xhigh"));

    let older = HttpClub::new("grok-legacy", "https://api.x.ai/v1", "grok-4.5", None);
    assert!(
        !older
            .reasoning_levels()
            .iter()
            .any(|level| level == "xhigh")
    );
    assert!(older.set_reasoning_effort("xhigh").is_none());
}

#[test]
fn qwen_sota_link_defaults_to_the_coding_plan_endpoint() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "qwen");
    for key in [
        "ANGEL_QWEN_KEY",
        "QWEN_API_KEY",
        "DASHSCOPE_API_KEY",
        "ANGEL_QWEN_URL",
        "QWEN_API_URL",
        "DASHSCOPE_API_URL",
        "ANGEL_QWEN_MODEL",
        "QWEN_MODEL",
        "DASHSCOPE_MODEL",
    ] {
        unsafe { std::env::remove_var(key) };
    }
    let build = || {
        optional_sota_http_club(
            "qwen",
            "qwen3.7-plus",
            &["ANGEL_QWEN_URL", "QWEN_API_URL", "DASHSCOPE_API_URL"],
            "https://coding-intl.dashscope.aliyuncs.com/v1",
            &["ANGEL_QWEN_MODEL", "QWEN_MODEL", "DASHSCOPE_MODEL"],
            Some("qwen3.7-plus"),
            &["ANGEL_QWEN_KEY", "QWEN_API_KEY", "DASHSCOPE_API_KEY"],
        )
    };
    assert!(build().is_none(), "no key means no seat");

    unsafe { std::env::set_var("ANGEL_QWEN_KEY", "sk-sp-test") };
    let (alias, club, _) = build().expect("a plan key configures the Qwen link");
    assert_eq!(alias, "qwen");
    assert_eq!(club.label(), "qwen3.7-plus");
    assert!(is_sota_label("qwen3.7-plus"));
    assert!(is_sota_label("qwen"));
    assert!(!is_sota_label("qwen3.6-27b-mtp-pi-tune"));
    unsafe { std::env::remove_var("ANGEL_QWEN_KEY") };
}

#[test]
fn grok_response_parser_reads_responses_api_text_and_citations() {
    let v = serde_json::json!({
        "output": [
            {
                "type": "message",
                "content": [
                    {
                        "type": "output_text",
                        "text": "fresh research summary"
                    }
                ]
            }
        ],
        "citations": ["https://x.ai/news"],
        "usage": {
            "input_tokens": 12,
            "output_tokens": 7,
            "reasoning_tokens": 3
        }
    });
    assert_eq!(
        extract_grok_text(&v).as_deref(),
        Some("fresh research summary")
    );
    assert_eq!(extract_grok_citations(&v), vec!["https://x.ai/news"]);
}

#[test]
fn http_club_records_openai_compatible_usage() {
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "model", None);
    assert_eq!(club.token_usage(), None);
    club.record_usage_json(&serde_json::json!({
        "usage": {
            "prompt_tokens": 12,
            "completion_tokens": 5,
            "completion_tokens_details": { "reasoning_tokens": 3 },
            "prompt_tokens_details": { "cached_tokens": 7 },
            "cache_creation_input_tokens": 4
        }
    }));
    assert_eq!(
        club.token_usage(),
        Some(TokenUsage {
            turns: 1,
            last_input: 12,
            last_output: 5,
            last_reasoning: 3,
            total_input: 12,
            total_output: 5,
            total_reasoning: 3,
        })
    );
    assert_eq!(
        club.cache_usage(),
        CacheUsage {
            control_requests: 0,
            read_input_tokens: 7,
            write_input_tokens: 4,
            read_accounting_responses: 1,
            write_accounting_responses: 1,
        }
    );
}

#[test]
fn http_club_records_deepseek_native_prompt_cache_usage() {
    let club = HttpClub::new("deepseek", "https://api.deepseek.com/v1", "model", None);
    club.record_usage_json(&serde_json::json!({
        "usage": {
            "prompt_tokens": 100,
            "completion_tokens": 5,
            "prompt_cache_hit_tokens": 75,
            "prompt_cache_miss_tokens": 25
        }
    }));
    assert_eq!(
        club.cache_usage(),
        CacheUsage {
            control_requests: 0,
            read_input_tokens: 75,
            write_input_tokens: 0,
            read_accounting_responses: 1,
            write_accounting_responses: 1,
        }
    );
    assert_eq!(
        crate::agent::turn::cache_hit_pct(club.cache_usage().read_input_tokens, 100),
        Some(75),
        "hits are counted inside prompt_tokens, so the reported input is the denominator"
    );
}

#[test]
fn http_club_exposes_exact_pinned_model_without_renaming_mode_tab() {
    let club = HttpClub::new("deepseek", "http://127.0.0.1:9/v1", "deepseek-v4-pro", None);
    assert_eq!(club.live_model_name(), None);
    assert_eq!(club.model_identity().as_deref(), Some("deepseek-v4-pro"));
    assert_eq!(club.label(), "deepseek");
}

#[test]
fn sota_moa_requires_multiple_links_by_default() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let one: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![(
        "deepseek".to_string(),
        Arc::new(PracticeClub {
            latency: Duration::ZERO,
        }),
        Arc::new(AtomicBool::new(true)),
    )];
    assert!(sota_moa_club(&[]).is_none());
    assert!(sota_moa_club(&one).is_none());

    let two: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "deepseek".to_string(),
            Arc::new(PracticeClub {
                latency: Duration::ZERO,
            }),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "longcat".to_string(),
            Arc::new(PracticeClub {
                latency: Duration::ZERO,
            }),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let moa = sota_moa_club(&two).expect("two configured links build a SOTA-MOA club");
    assert_eq!(moa.label(), "sota-moa");
    assert!(moa.reports_to_palace());
}

#[test]
fn tailnet_label_takes_first_dns_segment_lowercased() {
    assert_eq!(
        tailnet_label("Gpubox-1.tail-example.ts.net.").as_deref(),
        Some("gpubox-1")
    );
    assert_eq!(
        tailnet_label("compute-a.tail-example.ts.net.").as_deref(),
        Some("compute-a")
    );
    assert_eq!(tailnet_label("").as_deref(), None);
}

#[test]
fn parse_tailnet_disambiguates_by_dns_name() {
    let v = serde_json::json!({
        "Self": {
            "HostName": "Workstation",
            "DNSName": "workstation.tail.ts.net.",
            "TailscaleIPs": ["127.0.0.1", "fd7a::1"]
        },
        "Peer": {
            "k1": {
                "HostName": "Gpubox",
                "DNSName": "gpubox-1.tail.ts.net.",
                "TailscaleIPs": ["192.0.2.2", "fd7a::2"],
                "Online": true
            },
            "k2": {
                "HostName": "Gpubox",
                "DNSName": "gpubox.tail.ts.net.",
                "TailscaleIPs": ["192.0.2.5", "fd7a::3"],
                "Online": false
            },
            "k3": {
                "HostName": "compute-a",
                "DNSName": "compute-a.tail.ts.net.",
                "TailscaleIPs": ["192.0.2.3"],
                "Online": true
            }
        }
    });
    let m = parse_tailnet(&v);
    assert_eq!(m.get("gpubox-1").map(|h| h.ip.as_str()), Some("192.0.2.2"));
    assert_eq!(m.get("gpubox").map(|h| h.ip.as_str()), Some("192.0.2.5"));
    assert!(m["gpubox-1"].online && !m["gpubox"].online);
    assert!(m["workstation"].online, "Self defaults to online");
    assert_eq!(m["compute-a"].ip, "192.0.2.3");
}

#[test]
fn url_from_uses_tailnet_then_fallback() {
    let mut m = std::collections::HashMap::new();
    m.insert(
        "compute-a".to_string(),
        TailHost {
            ip: "192.0.2.3".into(),
            online: true,
        },
    );
    assert_eq!(
        url_from("compute-a", 8000, "9.9.9.9", &m),
        "http://192.0.2.3:8000/v1"
    );
    assert_eq!(
        url_from("ghost", 8080, "9.9.9.9", &m),
        "http://9.9.9.9:8080/v1"
    );
}

#[test]
fn every_discovered_host_folds_into_the_local_box() {
    for host in ["spark", "gpu-host", "workstation", "Some-Peer", ""] {
        assert_eq!(canonical_fleet_box(host), "local", "{host:?}");
    }
    let mut m = std::collections::HashMap::new();
    m.insert(
        "compute-a".to_string(),
        TailHost {
            ip: "192.0.2.9".into(),
            online: true,
        },
    );
    assert_eq!(
        url_from(" Compute-A ", 8001, "127.0.0.1", &m),
        "http://192.0.2.9:8001/v1"
    );
    assert!(host_online("compute-a", &m));
    assert_eq!(
        url_from("elsewhere", 8001, "127.0.0.1", &m),
        "http://127.0.0.1:8001/v1"
    );
}

#[test]
fn resolve_club_url_local_env_pin_wins_over_tailnet() {
    let _g = env_lock();
    let _url = ScopedEnv::set("ANGEL_LOCAL_URL", "http://127.0.0.1:8000/v1");
    let mut m = std::collections::HashMap::new();
    m.insert(
        "compute-a".to_string(),
        TailHost {
            ip: "192.0.2.3".into(),
            online: true,
        },
    );
    assert_eq!(
        resolve_club_url("LOCAL", "compute-a", 8000, "127.0.0.1", &m),
        "http://127.0.0.1:8000/v1"
    );
    let _clear = ScopedEnv::unset("ANGEL_LOCAL_URL");
    assert_eq!(
        resolve_club_url("LOCAL", "compute-a", 8000, "127.0.0.1", &m),
        "http://192.0.2.3:8000/v1"
    );
}

#[test]
fn missing_tailnet_host_uses_the_loopback_fallback() {
    let m = std::collections::HashMap::new();
    assert_eq!(
        url_from("gpubox", 8080, "127.0.0.1", &m),
        "http://127.0.0.1:8080/v1"
    );
}

#[test]
#[ignore = "needs the local tailscale daemon (run with --ignored)"]
fn tailnet_hosts_resolves_live_fleet() {
    let m = live_tailnet_hosts();
    assert!(!m.is_empty(), "tailscale returned no hosts");
    let peer = m.get("compute-a").expect("compute-a on the tailnet");
    assert!(peer.ip.starts_with("100."), "got {}", peer.ip);
    eprintln!(
        "resolved compute-a → {}",
        url_from("compute-a", 8000, "0.0.0.0", &m)
    );
}

#[cfg(unix)]
#[test]
fn tailnet_status_hang_is_bounded_and_fails_closed() {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "sleep 30 & wait"]);
    let started = Instant::now();

    let hosts = tailnet_hosts_from_command(command, Duration::from_millis(50));

    assert!(hosts.is_empty());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "hung tailnet probe exceeded its fixed failure boundary: {:?}",
        started.elapsed()
    );
}

#[test]
fn host_online_semantics() {
    let mut m = std::collections::HashMap::new();
    m.insert(
        "beta".to_string(),
        TailHost {
            ip: "100.0.0.1".into(),
            online: false,
        },
    );
    m.insert(
        "compute-a".to_string(),
        TailHost {
            ip: "100.0.0.2".into(),
            online: true,
        },
    );
    assert!(host_online("compute-a", &m));
    assert!(!host_online("beta", &m), "offline host not auto-selected");
    assert!(
        !host_online("absent", &m),
        "absent-from-tailnet → not selectable"
    );
    let empty = std::collections::HashMap::new();
    assert!(host_online("anything", &empty));
}

fn instant_practice() -> PracticeClub {
    PracticeClub {
        latency: Duration::ZERO,
    }
}

#[test]
fn attribution_wrappers_run_turn_dispatch_actual_answering_seat() {
    let _env = env_lock();
    let _yolo = ScopedEnv::set("ANGEL_YOLO", "0");
    let _skill = ScopedEnv::set("ANGEL_SKILL_HINT", "0");
    let _advisor = ScopedEnv::set("ANGEL_ADVISOR", "0");
    let _verify = ScopedEnv::set("ANGEL_VERIFY_BEFORE_DONE", "0");
    let _preflight = ScopedEnv::set("ANGEL_SOTA_MOA_TOOL_PREFLIGHT", "0");
    let _mode = ScopedEnv::set("ANGEL_MOA_MODE", "manual");
    struct Driver;
    struct Exhausted;
    impl Club for Exhausted {
        fn label(&self) -> &str {
            "exhausted-fixture"
        }
        fn respond(&self, _: &str) -> Result<String, String> {
            Err("quota exhausted: 429 insufficient_quota".into())
        }
    }
    impl Club for Driver {
        fn label(&self) -> &str {
            "actual-fixture-driver"
        }
        fn model_identity(&self) -> Option<String> {
            Some("actual-fixture-model".into())
        }
        fn respond(&self, _: &str) -> Result<String, String> {
            Ok("finished".into())
        }
        fn chat(&self, messages: &[ChatMsg], _: &[ToolDef]) -> Result<ClubReply, String> {
            if messages.iter().any(|m| m.role == ChatRole::Tool) {
                Ok(ClubReply::Text("finished".into()))
            } else {
                Ok(ClubReply::Calls(vec![ToolCall {
                    id: "identity-probe-1".into(),
                    name: "attribution_probe".into(),
                    args: serde_json::json!({}),
                }]))
            }
        }
    }
    struct Probe(Arc<Mutex<Vec<String>>>);
    impl crate::agent::harness::Tool for Probe {
        fn name(&self) -> &str {
            "attribution_probe"
        }
        fn def(&self) -> ToolDef {
            ToolDef {
                name: self.name().into(),
                description: "Offline attribution fixture".into(),
                params: serde_json::json!({"type":"object","properties":{}}),
            }
        }
        fn call(&self, _: &serde_json::Value) -> Result<String, String> {
            assert_eq!(
                crate::agent::harness::run_identity::live_turn().as_deref(),
                Some("fixture-loop-owner")
            );
            let stamped =
                crate::agent::tools::submit_identity::stamp("board submit --model copied", None)?
                    .unwrap();
            self.0.lock().unwrap().push(stamped.command);
            Ok("offline attribution observed; no process or network launched".into())
        }
    }
    let driver: Arc<dyn Club> = Arc::new(Driver);
    let wrappers: Vec<Box<dyn Club>> = vec![
        Box::new(crate::agent::swarm::SwarmClub::from_env(
            "swarm",
            driver.clone(),
        )),
        Box::new(
            crate::agent::swarm::SwarmClub::from_env("swarm", Arc::new(Exhausted))
                .with_quota_fallbacks(vec![driver.clone()]),
        ),
        Box::new(FallbackClub::new(vec![
            Arc::new(FailingCoordinatorDriver),
            driver,
        ])),
    ];
    for wrapper in wrappers {
        let observed = Arc::new(Mutex::new(Vec::new()));
        let mut registry = crate::agent::harness::ToolRegistry::with_defaults();
        registry.register(Box::new(Probe(observed.clone())));
        let _owner = crate::agent::harness::run_identity::LiveTurnScope::enter(Some(
            "fixture-loop-owner".into(),
        ));
        let mut history = vec![ChatMsg::user("Use attribution_probe once, then finish.")];
        let result = crate::agent::harness::run_turn(
            &*wrapper,
            &registry,
            &mut history,
            &AtomicBool::new(false),
            Some(3),
            &std::sync::mpsc::channel().0,
        );
        assert!(result.is_ok(), "{}: {result:?}", wrapper.label());
        let rows = observed.lock().unwrap();
        assert_eq!(rows.len(), 1, "{}: {history:?}", wrapper.label());
        assert!(
            rows[0].contains("--model 'actual-fixture-model' --harness 'angelX'"),
            "{}",
            rows[0]
        );
    }
}

#[test]
fn attribution_shared_fallback_keeps_concurrent_callers_separate() {
    let _env = env_lock();
    struct Seat(&'static str, bool);
    impl Club for Seat {
        fn label(&self) -> &str {
            self.0
        }
        fn model_identity(&self) -> Option<String> {
            Some(self.0.into())
        }
        fn respond(&self, prompt: &str) -> Result<String, String> {
            if self.1 && prompt.contains("fallback") {
                Err("quota exhausted".into())
            } else {
                Ok("answer".into())
            }
        }
    }
    let club = Arc::new(FallbackClub::new(vec![
        Arc::new(Seat("primary-seat", true)),
        Arc::new(Seat("fallback-seat", false)),
    ]));
    let barrier = Arc::new(std::sync::Barrier::new(2));
    std::thread::scope(|scope| {
        for (prompt, model) in [("primary", "primary-seat"), ("fallback", "fallback-seat")] {
            let club = club.clone();
            let barrier = barrier.clone();
            scope.spawn(move || {
                club.chat(&[ChatMsg::user(prompt)], &[]).unwrap();
                barrier.wait();
                assert_eq!(club.resolved_route_identity().model.as_deref(), Some(model));
                let _live = crate::agent::harness::run_identity::LiveModelScope::enter(
                    club.resolved_route_identity().model,
                );
                assert!(
                    crate::agent::tools::submit_identity::stamp("board submit", None)
                        .unwrap()
                        .unwrap()
                        .command
                        .contains(model)
                );
            });
        }
    });
}

struct FailingCoordinatorDriver;

impl Club for FailingCoordinatorDriver {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Err("upstream returned no text and no tool calls".to_string())
    }

    fn label(&self) -> &str {
        "beta"
    }

    fn chat(&self, _messages: &[ChatMsg], _tools: &[ToolDef]) -> Result<ClubReply, String> {
        Err("upstream returned no text and no tool calls".to_string())
    }
}

#[test]
fn practice_echoes_the_prompt() {
    assert!(
        instant_practice()
            .respond("hello angel")
            .unwrap()
            .contains("hello angel")
    );
}

#[test]
fn practice_handles_empty_input() {
    assert_eq!(instant_practice().respond("   ").unwrap(), "…");
}

#[test]
fn practice_reports_its_label() {
    assert_eq!(PracticeClub::new().label(), "practice");
}

#[test]
fn in_hand_mode_is_cached_until_the_active_route_changes() {
    let bag = Bag::for_render_test(&[("alpha", &[("swarm", true), ("gemma", true)])]);
    let first = bag.in_hand_mode();
    let second = bag.in_hand_mode();
    assert_eq!(first, second);
    let chrome = bag.in_hand_chrome();
    assert_eq!(chrome.mode.as_deref(), first.as_deref());
    assert_eq!(chrome.route, bag.in_hand().route_identity());
    assert_eq!(bag.in_hand_route_identity(), chrome.route);
    assert!(
        std::sync::Arc::ptr_eq(&chrome, &bag.in_hand_chrome()),
        "second call must reuse the same in-hand chrome Arc"
    );
    assert!(
        bag.cached_in_hand_mode
            .lock()
            .expect("in-hand mode cache")
            .is_some(),
        "second call must have filled the FrameChrome cache"
    );
}

#[test]
fn banned_boxes_release_path_is_seed_once() {
    let src = include_str!("../../../cockpit/src/agent/club/bag.rs");
    let start = src
        .find("pub(crate) fn banned_boxes()")
        .expect("banned_boxes present");
    let body = &src[start..];
    let end = body
        .find("\n/// An **agent**")
        .expect("agent docs follow banned_boxes");
    let body = &body[..end];
    assert!(
        body.contains("OnceLock") && body.contains("cfg(not(test))"),
        "release roster must not getenv ANGEL_BANNED_BOXES every call:\n{body}"
    );
}

#[test]
fn banned_boxes_parses_comma_list_and_ignores_empty() {
    let _env = env_lock();
    {
        let _unset = crate::tests::TestEnvGuard::unset("ANGEL_BANNED_BOXES");
        assert!(super::banned_boxes().is_empty());
    }
    {
        let _set = crate::tests::TestEnvGuard::set("ANGEL_BANNED_BOXES", " Alpha, ,beta ");
        let banned = super::banned_boxes();
        assert_eq!(banned.as_ref(), ["alpha", "beta"]);
    }
}

#[test]
fn tabs_are_cached_until_generation_or_availability_changes() {
    let bag = Bag::for_render_test(&[("alpha", &[("swarm", true)]), ("beta", &[("qwen", true)])]);
    let first = bag.tabs();
    let second = bag.tabs();
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "unchanged bag must reuse the tab-strip Arc"
    );
}

#[test]
fn practice_chat_falls_back_to_respond() {
    let reply = instant_practice()
        .chat(&[ChatMsg::user("ping")], &[])
        .unwrap();
    match reply {
        ClubReply::Text(t) => assert!(t.contains("ping")),
        ClubReply::Calls(_) => panic!("practice swing should never call tools"),
    }
}

#[test]
fn user_message_without_media_serializes_as_string() {
    let msgs = messages_to_json(&[ChatMsg::user("hi")], true);
    assert_eq!(msgs[0]["content"], serde_json::json!("hi"));
}

#[test]
fn user_message_with_image_serializes_as_parts() {
    let media = Media::Image {
        mime: "image/png".into(),
        b64: "AAAA".into(),
    };
    let msgs = messages_to_json(
        &[ChatMsg::user_with_media("what is this", vec![media])],
        true,
    );
    let content = &msgs[0]["content"];
    assert!(content.is_array(), "content should be a parts array");
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "image_url");
    assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
}

#[test]
fn cloned_messages_share_immutable_media_and_tool_call_payloads() {
    let media_message = ChatMsg::user_with_media(
        "inspect",
        vec![Media::Image {
            mime: "image/png".into(),
            b64: "A".repeat(512 * 1024),
        }],
    );
    let media_clone = media_message.clone();
    assert!(std::sync::Arc::ptr_eq(
        &media_message.attachments,
        &media_clone.attachments
    ));
    assert!(std::sync::Arc::ptr_eq(
        &media_message.content,
        &media_clone.content
    ));

    let call_message = ChatMsg::assistant_calls(vec![ToolCall {
        id: "call-1".to_string(),
        name: "write_blob".to_string(),
        args: serde_json::json!({"payload": "B".repeat(512 * 1024)}),
    }]);
    let call_clone = call_message.clone();
    assert!(std::sync::Arc::ptr_eq(
        &call_message.tool_calls,
        &call_clone.tool_calls
    ));
    assert!(std::sync::Arc::ptr_eq(
        &call_message.content,
        &call_clone.content
    ));

    let text_message = ChatMsg::user("C".repeat(512 * 1024));
    let text_clone = text_message.clone();
    assert!(std::sync::Arc::ptr_eq(
        &text_message.content,
        &text_clone.content
    ));

    let encoded = serde_json::to_string(&call_clone).unwrap();
    let decoded: ChatMsg = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.tool_calls.len(), 1);
    assert_eq!(decoded.tool_calls[0].args, call_message.tool_calls[0].args);
    let wire: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert!(
        wire["content"].is_string(),
        "ChatMsg.content must stay a JSON string, got {wire}"
    );
}

#[test]
#[ignore = "spawns a node mock helper; run with --ignored"]
fn pxpipe_persistent_daemon_reuses_one_helper_process() {
    let _guard = env_lock();
    let script = r#"
let n = 0
let buf = Buffer.alloc(0)
let header = null
for await (const chunk of process.stdin) {
  buf = Buffer.concat([buf, Buffer.from(chunk)])
  for (;;) {
    if (!header) {
      const nl = buf.indexOf(0x0a)
      if (nl < 0) break
      header = JSON.parse(buf.subarray(0, nl).toString('utf8'))
      buf = buf.subarray(nl + 1)
    }
    if (buf.length < header.len) break
    const body = buf.subarray(0, header.len)
    buf = buf.subarray(header.len)
    const out = Buffer.from(`${process.pid}:${++n}:${header.api}:${body.toString('utf8')}`)
    header = null
    process.stdout.write(JSON.stringify({ ok: true, len: out.length }) + '\n')
    process.stdout.write(out)
  }
}
"#;
    let path = std::env::temp_dir().join(format!("angel_pxmock_{}.mjs", std::process::id()));
    std::fs::write(&path, script).unwrap();
    let saved = std::env::var_os("ANGEL_PXPIPE_HELPER");
    unsafe { std::env::set_var("ANGEL_PXPIPE_HELPER", &path) };

    let a = run_pxpipe_helper(PxpipeApi::ChatCompletions, "openai", "gpt-5.5", b"hello")
        .expect("first daemon round-trip");
    let b = run_pxpipe_helper(PxpipeApi::Responses, "openai", "gpt-5.5", b"world")
        .expect("second daemon round-trip");
    let a = String::from_utf8(a).unwrap();
    let b = String::from_utf8(b).unwrap();
    let (pid_a, rest_a) = a.split_once(':').expect("pid:...");
    let (pid_b, rest_b) = b.split_once(':').expect("pid:...");
    assert_eq!(rest_a, "1:chat:hello", "{a}");
    assert_eq!(rest_b, "2:responses:world", "{b}");
    assert_eq!(pid_a, pid_b, "both requests must ride one helper process");

    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_PXPIPE_HELPER", v) },
        None => unsafe { std::env::remove_var("ANGEL_PXPIPE_HELPER") },
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn pxpipe_default_scope_is_openai_image_capable_family_only() {
    let _guard = env_lock();
    assert!(pxpipe_model_allowed("openai", "gpt-5.5", None));
    assert!(pxpipe_model_allowed("gpt-5.5", "gpt-5.5", None));
    assert!(pxpipe_model_allowed("codex", "gpt-5.6", None));
    assert!(pxpipe_model_allowed("openai", "gpt-5.6[fast]", None));
    assert!(!pxpipe_model_allowed("openai", "text-router", None));
    assert!(!pxpipe_model_allowed("codex", "codex-mini-latest", None));
    assert!(!pxpipe_model_allowed("deepseek", "deepseek-v4-pro", None));
    assert!(!pxpipe_model_allowed("longcat", "LongCat-2.0", None));
    assert!(!pxpipe_model_allowed("cerebras", "cerebras", None));
}

#[test]
fn pxpipe_model_scope_respects_explicit_list_and_off() {
    assert!(!pxpipe_model_allowed("openai", "gpt-5.5", Some("off")));
    assert!(pxpipe_model_allowed(
        "longcat",
        "LongCat-2.0",
        Some("longcat")
    ));
    assert!(pxpipe_model_allowed(
        "gpt-5.6-preview",
        "gpt-5.6-preview",
        Some("gpt-5.6")
    ));
    assert!(!pxpipe_model_allowed(
        "deepseek",
        "deepseek-v4-pro",
        Some("gpt-5.6")
    ));
}

#[test]
fn pxpipe_transform_missing_helper_fails_open_unless_required() {
    let _guard = env_lock();
    let saved_pxpipe = std::env::var_os("ANGEL_PXPIPE");
    let saved_helper = std::env::var_os("ANGEL_PXPIPE_HELPER");
    let saved_models = std::env::var_os("ANGEL_PXPIPE_MODELS");
    let saved_required = std::env::var_os("ANGEL_PXPIPE_REQUIRED");

    unsafe { std::env::set_var("ANGEL_PXPIPE", "1") };
    unsafe {
        std::env::set_var(
            "ANGEL_PXPIPE_HELPER",
            "/definitely/not/pxpipe-transform.mjs",
        )
    };
    unsafe { std::env::set_var("ANGEL_PXPIPE_MODELS", "openai") };
    unsafe { std::env::remove_var("ANGEL_PXPIPE_REQUIRED") };

    let body = br#"{"model":"gpt-5.5","messages":[]}"#.to_vec();
    let transformed = maybe_pxpipe_transform(
        PxpipeApi::ChatCompletions,
        "openai",
        "gpt-5.5",
        body.clone(),
    )
    .expect("fail-open returns the original body");
    assert_eq!(transformed, body);

    unsafe { std::env::set_var("ANGEL_PXPIPE_REQUIRED", "1") };
    let err = maybe_pxpipe_transform(
        PxpipeApi::ChatCompletions,
        "openai",
        "gpt-5.5",
        body.clone(),
    )
    .expect_err("required pxpipe should fail closed");
    assert!(err.contains("pxpipe transform failed"), "{err}");

    match saved_pxpipe {
        Some(v) => unsafe { std::env::set_var("ANGEL_PXPIPE", v) },
        None => unsafe { std::env::remove_var("ANGEL_PXPIPE") },
    }
    match saved_helper {
        Some(v) => unsafe { std::env::set_var("ANGEL_PXPIPE_HELPER", v) },
        None => unsafe { std::env::remove_var("ANGEL_PXPIPE_HELPER") },
    }
    match saved_models {
        Some(v) => unsafe { std::env::set_var("ANGEL_PXPIPE_MODELS", v) },
        None => unsafe { std::env::remove_var("ANGEL_PXPIPE_MODELS") },
    }
    match saved_required {
        Some(v) => unsafe { std::env::set_var("ANGEL_PXPIPE_REQUIRED", v) },
        None => unsafe { std::env::remove_var("ANGEL_PXPIPE_REQUIRED") },
    }
}

#[cfg(unix)]
#[test]
fn pxpipe_oneshot_hung_helper_is_killed_at_the_request_deadline() {
    let _guard = env_lock();
    let path = std::env::temp_dir().join(format!(
        "angel-pxpipe-hang-{}-{}.sh",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    std::fs::write(&path, "#!/bin/sh\nsleep 30 & wait\n").unwrap();
    let _persistent = ScopedEnv::set("ANGEL_PXPIPE_PERSISTENT", "0");
    let _node = ScopedEnv::set("ANGEL_PXPIPE_NODE", "/bin/sh");
    let _helper = ScopedEnv::set("ANGEL_PXPIPE_HELPER", path.to_str().unwrap());
    let _timeout = ScopedEnv::set("ANGEL_PXPIPE_TIMEOUT_MS", "50");
    let started = Instant::now();

    let error = run_pxpipe_helper(
        PxpipeApi::Responses,
        "openai",
        "gpt-5.5",
        br#"{"model":"gpt-5.5"}"#,
    )
    .unwrap_err();

    assert!(error.contains("timed out after 50ms"), "{error}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "pxpipe request remained blocked after its deadline: {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn sota_tuned_http_body_keeps_native_output_shape_by_default() {
    let _guard = env_lock();
    let saved = std::env::var_os("ANGEL_SOTA_CAVEMAN");
    unsafe { std::env::remove_var("ANGEL_SOTA_CAVEMAN") };

    let club =
        HttpClub::new("sota-caveman-probe", "https://sota.example/v1", "m", None).sota_tuned();
    let body = club
        .build_body(&[ChatMsg::user("answer this")], &[], false)
        .expect("build SOTA body");
    let messages = body["messages"].as_array().expect("messages array");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "answer this");

    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_SOTA_CAVEMAN", v) },
        None => unsafe { std::env::remove_var("ANGEL_SOTA_CAVEMAN") },
    }
}

#[test]
fn caveman_is_on_by_default_for_a_self_hosted_link_and_its_reasoning() {
    let _guard = env_lock();
    let ask = [ChatMsg::user("answer this")];
    let local = HttpClub::new("peer-box", "http://100.64.0.7:8000/v1", "m", None);
    let _default = ScopedEnv::unset("ANGEL_SOTA_CAVEMAN");
    let body = local.build_body(&ask, &[], false).expect("local body");
    let brevity = body["messages"][0]["content"].as_str().unwrap_or_default();
    assert_eq!(brevity, "⠵⠁⠵⠉⠵⠋", "marker, full level, rules: {body}");
    assert_eq!(body["messages"][1]["content"], "answer this");
    let public = HttpClub::new("gateway", "https://gateway.example/v1", "m", None);
    let body = public.build_body(&ask, &[], false).expect("public body");
    assert_eq!(
        body["messages"].as_array().expect("messages").len(),
        1,
        "{body}"
    );
    let _off = ScopedEnv::set("ANGEL_SOTA_CAVEMAN", "0");
    let body = local.build_body(&ask, &[], false).expect("local body");
    assert_eq!(
        body["messages"].as_array().expect("messages").len(),
        1,
        "{body}"
    );
}

#[test]
fn sota_caveman_can_be_enabled_for_http_body() {
    let _guard = env_lock();
    let saved = std::env::var_os("ANGEL_SOTA_CAVEMAN");
    unsafe { std::env::set_var("ANGEL_SOTA_CAVEMAN", "1") };

    let club = HttpClub::new("sota-caveman-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = club
        .build_body(&[ChatMsg::user("answer this")], &[], false)
        .expect("build SOTA body");
    let messages = body["messages"].as_array().expect("messages array");
    assert_eq!(messages[0]["role"], "system");
    assert!(
        messages[0]["content"]
            .as_str()
            .unwrap_or_default()
            .contains("⠵⠁⠵⠉⠵⠋"),
        "{body}"
    );
    assert_eq!(messages[1]["content"], "answer this");

    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_SOTA_CAVEMAN", v) },
        None => unsafe { std::env::remove_var("ANGEL_SOTA_CAVEMAN") },
    }
}

#[test]
fn image_from_path_reads_and_encodes() {
    let p = std::env::temp_dir().join(format!("angel_img_{}.png", std::process::id()));
    image::RgbImage::from_pixel(1, 1, image::Rgb([0, 0, 0]))
        .save(&p)
        .unwrap();
    match Media::image_from_path(&p).unwrap() {
        Media::Image { mime, b64 } => {
            assert_eq!(mime, "image/png");
            assert!(!b64.is_empty());
        }
        _ => panic!("expected image"),
    }
    let _ = std::fs::remove_file(&p);
}

#[test]
fn reported_model_id_accepts_common_models_shapes() {
    assert_eq!(
        HttpClub::reported_model_id(&serde_json::json!({
            "data": [{ "id": "qwen-live" }]
        }))
        .as_deref(),
        Some("qwen-live")
    );
    assert_eq!(
        HttpClub::reported_model_id(&serde_json::json!({
            "models": [{ "name": "llama-live" }]
        }))
        .as_deref(),
        Some("llama-live")
    );
    assert_eq!(HttpClub::reported_model_id(&serde_json::json!({})), None);
}

fn serve_counted_json(
    body: &'static str,
) -> (
    String,
    Arc<std::sync::atomic::AtomicUsize>,
    Arc<AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{ErrorKind, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_server = Arc::clone(&hits);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_server = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        while !stop_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut sock, _)) => {
                    hits_server.fetch_add(1, Ordering::SeqCst);
                    let mut request = [0u8; 2048];
                    let _ = sock.read(&mut request);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(response.as_bytes());
                    let _ = sock.flush();
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
    });
    (format!("http://{addr}"), hits, stop, handle)
}

#[test]
fn concurrent_model_resolution_is_single_flight() {
    let (base, hits, stop, server) = serve_counted_json(r#"{"data":[{"id":"gemma4"}]}"#);
    let club = Arc::new(HttpClub::new("gemma", base, "", None));
    let barrier = Arc::new(std::sync::Barrier::new(17));
    std::thread::scope(|scope| {
        for _ in 0..16 {
            let club = Arc::clone(&club);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                barrier.wait();
                let body = club.build_body(&[ChatMsg::user("hi")], &[], false).unwrap();
                assert_eq!(body["model"], "gemma4");
            });
        }
        barrier.wait();
    });
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "a shared cold HttpClub must query /models once, not once per agent"
    );
}

#[test]
fn concurrent_metadata_resolution_is_single_flight() {
    let (base, hits, stop, server) =
        serve_counted_json(r#"{"default_generation_settings":{"n_ctx":32768}}"#);
    let club = Arc::new(HttpClub::new("gemma", format!("{base}/v1"), "gemma4", None));
    let barrier = Arc::new(std::sync::Barrier::new(17));
    std::thread::scope(|scope| {
        for _ in 0..16 {
            let club = Arc::clone(&club);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                barrier.wait();
                assert_eq!(club.metadata().unwrap().context_window, 32768);
            });
        }
        barrier.wait();
    });
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "metadata refresh must not stampede /props under a cold swarm wave"
    );
}

#[test]
fn a_cloud_seat_skips_the_llama_cpp_props_probes() {
    let (base, hits, stop, server) = serve_counted_json(r#"{"data":[{"id":"deepseek-flash"}]}"#);
    let club = HttpClub::new(
        "deepseek-flash",
        format!("{base}/v1"),
        "deepseek-flash",
        None,
    )
    .with_provider_contract(ProviderContract::DeepSeek);
    let _ = club.metadata();
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "one /models request, no /props"
    );
}

#[test]
fn live_bag_picks_driver_when_up() {
    let _guard = env_lock();
    let Some(url) = std::env::var("ANGEL_SPARK_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
    else {
        eprintln!("ANGEL_SPARK_URL is absent; skipping explicit live bag contract");
        return;
    };
    let probe = HttpClub::new("spark", url, "qwopus-coder", None);
    if !probe.is_ready() {
        eprintln!("spark down; skipping live bag test");
        return;
    }
    let bag = Bag::standard();
    eprintln!("live bag in_hand = {}", bag.in_hand_label());
    assert!(
        bag.agents[bag.in_hand].available(),
        "the in-hand box must be reachable (never a broken endpoint), got {}",
        bag.in_hand_label()
    );
}

#[test]
fn live_brain_settles_off_a_dead_default() {
    let _guard = crate::tests::env_lock();
    let _driver = ScopedEnv::unset("ANGEL_DRIVER");
    let Some(url) = std::env::var("ANGEL_TURBO_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
    else {
        eprintln!("ANGEL_TURBO_URL is absent; skipping explicit live settle contract");
        return;
    };
    let turbo = HttpClub::new("turbo-probe", url, "probe", None);
    if !turbo.is_ready() {
        eprintln!("no local model up; skipping live settle test");
        return;
    }
    let mut bag = Bag::standard();
    eprintln!(
        "initial in_hand = {} (pessimistic: floor until a model loads)",
        bag.in_hand_label()
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut settled = None;
    while Instant::now() < deadline {
        bag.settle_brain();
        let club = bag.in_hand();
        if bag.in_hand_label() != "practice" && club.is_available() {
            settled = Some(bag.in_hand_label().to_string());
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let label = settled.unwrap_or_else(|| {
        panic!(
            "brain never settled on a reachable model (stuck on {})",
            bag.in_hand_label()
        )
    });
    eprintln!("brain settled on reachable box: {label}");
    match bag.in_hand().respond("Reply with the single word: ok") {
        Ok(reply) => eprintln!("settled brain replied ok ({} chars)", reply.len()),
        Err(e) => panic!("settled brain still errored: {e}"),
    }
}

#[test]
#[ignore = "requires an explicitly provisioned live Turbo endpoint"]
fn live_turbo_chat_canonical_surface() {
    let url = std::env::var("ANGEL_TURBO_URL")
        .expect("ANGEL_TURBO_URL must explicitly name the live Turbo endpoint");
    let club = HttpClub::new(
        "turbo",
        url,
        std::env::var("ANGEL_TURBO_MODEL").unwrap_or_default(),
        std::env::var("ANGEL_BRAIN_KEY").ok(),
    );
    assert!(
        club.is_ready(),
        "Turbo is unavailable; the explicit canonical live-chat contract did not run"
    );
    let reply = club.respond("Reply with exactly: nex2 online").unwrap();
    eprintln!("turbo reply: {reply}");
    assert!(!reply.trim().is_empty(), "turbo should reply");
}

struct LabelClub(&'static str);

impl Club for LabelClub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok("ok".to_string())
    }

    fn label(&self) -> &str {
        self.0
    }
}

struct LiveModelClub {
    label: &'static str,
    model: &'static str,
}

impl Club for LiveModelClub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok("ok".to_string())
    }

    fn label(&self) -> &str {
        self.label
    }

    fn live_model_name(&self) -> Option<String> {
        Some(self.model.to_string())
    }
}

fn slot(label: &str, available: bool) -> Slot {
    Slot {
        label: label.to_string(),
        club: Arc::new(instant_practice()),
        available: Arc::new(AtomicBool::new(available)),
    }
}

fn learned_club(label: &str, model_id: &str) -> HttpClub {
    let club = HttpClub::new(label, "http://127.0.0.1:1", "", None).follow_backend();
    club.remember_reported_model(&serde_json::json!({"data": [{"id": model_id}]}));
    club
}

fn solo(name: &str, available: bool) -> Agent {
    Agent {
        name: name.to_string(),
        slots: vec![slot(name, available)],
        active: 0,
    }
}

fn bag_of(agents: Vec<Agent>) -> Bag {
    Bag {
        named_local_modes: false,
        codex_startup: None,
        agents,
        in_hand: 0,
        discovery_rx: None,
        meta: Vec::new(),
        driver_pref: None,
        pending_brain: false,
        generation: 0,
        cached_route_choices: std::sync::Mutex::new(None),
        cached_tabs: std::sync::Mutex::new(None),
        cached_in_hand_mode: std::sync::Mutex::new(None),
    }
}

fn boxes(avail: &[bool]) -> Bag {
    bag_of(
        avail
            .iter()
            .enumerate()
            .map(|(i, &a)| solo(&format!("box{i}"), a))
            .collect(),
    )
}

#[test]
fn route_choices_reuse_one_snapshot_across_idle_maintenance() {
    let mut bag = Bag::for_reasoning_render_test();
    let first = bag.route_choices();

    for _ in 0..32 {
        bag.drain_discovered();
        bag.settle_brain();
        let current = bag.route_choices();
        assert!(
            Arc::ptr_eq(&first, &current),
            "idle maintenance rebuilt the immutable route snapshot"
        );
    }
}

#[test]
fn route_choices_invalidate_on_availability_and_effort_changes() {
    let bag = Bag::for_reasoning_render_test();
    let initial = bag.route_choices();

    bag.set_route_available_for_test(1, 0, false);
    let unavailable = bag.route_choices();
    assert!(!Arc::ptr_eq(&initial, &unavailable));
    assert!(!unavailable[1].available);
    assert!(Arc::ptr_eq(&unavailable, &bag.route_choices()));

    assert_eq!(bag.set_reasoning_effort("high").as_deref(), Some("high"));
    let high = bag.route_choices();
    assert!(!Arc::ptr_eq(&unavailable, &high));
    assert_eq!(high[0].reasoning_effort.as_deref(), Some("high"));
    assert!(Arc::ptr_eq(&high, &bag.route_choices()));
}

#[test]
fn route_choices_invalidate_when_a_live_checkpoint_changes() {
    let club = Arc::new(learned_club("fleet", "model-old"));
    let bag = bag_of(vec![Agent {
        name: "fleet".to_string(),
        slots: vec![Slot {
            label: "fleet".to_string(),
            club: Arc::clone(&club) as Arc<dyn Club>,
            available: Arc::new(AtomicBool::new(true)),
        }],
        active: 0,
    }]);
    let old = bag.route_choices();
    assert_eq!(old[0].model, "model-old");

    club.remember_reported_model(&serde_json::json!({"data": [{"id": "model-new"}]}));
    let new = bag.route_choices();
    assert!(!Arc::ptr_eq(&old, &new));
    assert_eq!(new[0].model, "model-new");
    assert!(Arc::ptr_eq(&new, &bag.route_choices()));
}

#[test]
fn tab_cycles_boxes() {
    let mut bag = boxes(&[true, true]);
    bag.cycle();
    assert_eq!(bag.in_hand, 1);
    bag.cycle();
    assert_eq!(bag.in_hand, 0);
}

#[test]
fn tab_skips_offline_boxes() {
    let mut bag = boxes(&[true, false, true]);
    bag.cycle();
    assert_eq!(bag.in_hand, 2, "Tab should skip the offline middle box");
    bag.cycle();
    assert_eq!(bag.in_hand, 0, "Tab wraps, still skipping the offline box");
}

#[test]
fn tab_with_no_other_reachable_box_stays_put() {
    let mut bag = boxes(&[true, false, false]);
    bag.cycle();
    assert_eq!(bag.in_hand, 0);
}

#[test]
fn tabs_hide_offline_boxes_but_keep_in_hand() {
    let bag = boxes(&[false, true, false]);
    let tabs = bag.tabs();
    let seen: Vec<(bool, bool)> = tabs.iter().map(|t| (t.in_hand, t.available)).collect();
    assert_eq!(tabs.len(), 2, "only in-hand + reachable boxes are shown");
    assert_eq!(
        seen[0],
        (true, false),
        "in-hand box shown even while offline"
    );
    assert_eq!(seen[1], (false, true), "the reachable box is shown");
}

#[test]
fn tabs_hide_practice_floor() {
    let bag = Bag::practice_only();
    assert!(
        bag.tabs().is_empty(),
        "practice is an internal floor, not a selectable TUI model"
    );

    let mut bag = bag_of(vec![solo("practice", true), solo("beta", true)]);
    bag.cycle();
    assert_eq!(bag.in_hand_label(), "beta");
    assert_eq!(bag.tabs().len(), 1);
    assert_eq!(bag.tabs()[0].label, "beta");
}

#[test]
fn settle_moves_off_a_fully_offline_box() {
    let mut bag = boxes(&[false, true]);
    bag.settle_in_hand();
    assert_eq!(bag.in_hand, 1);
    bag.settle_in_hand();
    assert_eq!(bag.in_hand, 1);
}

#[test]
fn subcontrol_cycles_modes_skipping_offline_and_reports_mode() {
    let alpha = Agent {
        name: "alpha".to_string(),
        slots: vec![
            slot("swarm", true),
            slot("gemma", true),
            slot("coder", false),
        ],
        active: 0,
    };
    let mut bag = bag_of(vec![alpha, solo("gpubox", true)]);
    assert_eq!(bag.in_hand_label(), "alpha");
    assert_eq!(bag.in_hand_mode().as_deref(), Some("swarm"));
    bag.cycle_sub(true);
    assert_eq!(
        bag.in_hand_mode().as_deref(),
        Some("gemma"),
        "→ moves to the next live mode"
    );
    bag.cycle_sub(true);
    assert_eq!(
        bag.in_hand_mode().as_deref(),
        Some("swarm"),
        "skips offline coder, wraps to swarm"
    );
    bag.cycle_sub(false);
    assert_eq!(
        bag.in_hand_mode().as_deref(),
        Some("gemma"),
        "← moves back, still skipping coder"
    );
    bag.cycle();
    assert_eq!(bag.in_hand_label(), "gpubox");
    assert_eq!(bag.in_hand_mode().as_deref(), None);
    bag.cycle_sub(true);
    assert_eq!(bag.in_hand_mode().as_deref(), None);
}

#[test]
fn settle_keeps_the_box_and_switches_to_a_live_mode() {
    let alpha = Agent {
        name: "alpha".to_string(),
        slots: vec![slot("swarm", false), slot("gemma", true)],
        active: 0,
    };
    let mut bag = bag_of(vec![alpha, solo("gpubox", true)]);
    bag.settle_in_hand();
    assert_eq!(
        bag.in_hand_label(),
        "alpha",
        "stays on the box that's still up"
    );
    assert_eq!(
        bag.in_hand_mode().as_deref(),
        Some("gemma"),
        "moves to the live mode"
    );
}

#[test]
fn tab_landing_settles_onto_a_live_mode() {
    let box1 = Agent {
        name: "box1".to_string(),
        slots: vec![slot("dead", false), slot("live", true)],
        active: 0,
    };
    let mut bag = bag_of(vec![solo("box0", true), box1]);
    bag.cycle();
    assert_eq!(bag.in_hand, 1);
    assert_eq!(bag.in_hand_mode().as_deref(), Some("live"));
}

#[test]
fn follow_backend_adopts_a_swapped_checkpoint() {
    let club = learned_club("beta", "nex2-mini");
    assert_eq!(club.live_model_name().as_deref(), Some("nex2-mini"));
    club.remember_reported_model(&serde_json::json!({"data": [{"id": "ornith-1.0-35b-turbo"}]}));
    assert_eq!(
        club.live_model_name().as_deref(),
        Some("ornith-1.0-35b-turbo")
    );
    let pinned = HttpClub::new("sota", "http://127.0.0.1:1", "deepseek-v4-pro", None);
    pinned.remember_reported_model(&serde_json::json!({"data": [{"id": "other-model"}]}));
    assert_eq!(pinned.live_model_name(), None);
}

#[test]
fn display_label_prefers_the_live_checkpoint() {
    let live = Slot {
        label: "gemma".to_string(),
        club: Arc::new(learned_club("gemma", "Qwen3.6-27B-MTP-pi-tune-Q4_K_M.gguf")),
        available: Arc::new(AtomicBool::new(true)),
    };
    assert_eq!(live.display_label(), "qwen3.6-27b-mtp-pi-tune");
    assert_eq!(slot("swarm", true).display_label(), "swarm");
}

#[test]
fn resolve_driver_matches_a_live_model_id() {
    let mut agents = vec![Agent {
        name: "gpubox".to_string(),
        slots: vec![Slot {
            label: "gpubox".to_string(),
            club: Arc::new(learned_club(
                "gpubox",
                "Qwen3.6-27B-MTP-pi-tune-Q4_K_M.gguf",
            )),
            available: Arc::new(AtomicBool::new(true)),
        }],
        active: 0,
    }];
    assert_eq!(
        resolve_driver(&mut agents, "Qwen3.6-27B-MTP-pi-tune-Q4_K_M.gguf"),
        Some(0)
    );
    assert_eq!(
        resolve_driver(&mut agents, "qwen3.6-27b-mtp-pi-tune"),
        Some(0)
    );
    assert_eq!(resolve_driver(&mut agents, "no-such-model"), None);
}

#[test]
fn brain_election_scores_the_live_checkpoint() {
    let (a_up, b_up) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicBool::new(true)),
    );
    let boxed = |name: &str, id: &str, avail: &Arc<AtomicBool>| Agent {
        name: name.to_string(),
        slots: vec![Slot {
            label: name.to_string(),
            club: Arc::new(learned_club(name, id)),
            available: Arc::clone(avail),
        }],
        active: 0,
    };
    let mut bag = bag_of(vec![
        boxed("small", "tiny-7b", &a_up),
        boxed("big", "ornith-1.0-35b-turbo", &b_up),
    ]);
    let meta = |agent, avail: &Arc<AtomicBool>| SlotMeta {
        agent,
        slot: 0,
        model: String::new(),
        n_params: None,
        is_swarm: false,
        auto: true,
        available: Arc::clone(avail),
    };
    bag.meta = vec![meta(0, &a_up), meta(1, &b_up)];
    bag.pending_brain = true;
    bag.settle_brain();
    assert_eq!(
        bag.in_hand_label(),
        "big",
        "election must score the live 35B id, not the empty startup snapshot"
    );
}

#[test]
fn endpoint_host_port_parses_only_plain_http() {
    assert_eq!(
        parse_endpoint_host_port("http://100.1.2.3:8090/v1"),
        Some(("100.1.2.3".to_string(), 8090))
    );
    assert_eq!(
        parse_endpoint_host_port("http://127.0.0.1:8777"),
        Some(("127.0.0.1".to_string(), 8777))
    );
    assert_eq!(
        parse_endpoint_host_port("http://localhost:8080/v1/"),
        Some(("localhost".to_string(), 8080))
    );
    assert_eq!(
        parse_endpoint_host_port("https://api.deepseek.com/v1"),
        None
    );
    assert_eq!(parse_endpoint_host_port("http://nohost/v1"), None);
}

#[test]
fn hydra_targets_take_only_chat_surfaces() {
    let v = serde_json::json!({"ok": true, "surfaces": [
        {"surface_id": "peer-a:8090", "host_id": "peer-a",
         "endpoint": "http://192.0.2.4:8090/v1",
         "model_id": "qwen3.6-35b", "roles": ["chat"]},
        {"surface_id": "peer-b:8001", "host_id": "Peer-B",
         "endpoint": "http://127.0.0.1:8001/v1",
         "model_id": "qwen3.6-27b", "roles": ["chat"]},
        {"surface_id": "peer-c.trellis.3dgen", "host_id": "peer-c",
         "endpoint": "http://127.0.0.1:18080/v1",
         "model_id": "microsoft/TRELLIS.2-4B", "roles": ["asset.3d", "image-to-3d"]},
        {"surface_id": "cloud", "host_id": "cloud",
         "endpoint": "https://api.example.com/v1", "roles": ["chat"]},
        {"surface_id": "x", "host_id": "",
         "endpoint": "http://198.51.100.2:8012", "roles": ["chat"]},
    ]});
    assert_eq!(
        parse_hydra_chat_targets(&v),
        vec![
            ("local".to_string(), "192.0.2.4".to_string(), 8090),
            ("local".to_string(), "127.0.0.1".to_string(), 8001),
            ("local".to_string(), "198.51.100.2".to_string(), 8012),
        ]
    );
    assert!(parse_hydra_chat_targets(&serde_json::json!({"ok": false})).is_empty());
}

#[test]
fn default_scan_ports_are_standard_server_ports() {
    let _guard = env_lock();
    let _ports = ScopedEnv::unset("ANGEL_SCAN_PORTS");
    let ports = scan_ports();
    for port in [8080, 8000, 1234, 11434, 30000] {
        assert!(ports.contains(&port), "{port} missing from {ports:?}");
    }
    for port in [8093, 8002, 18888, 8360, 8011, 8090, 8092] {
        assert!(!ports.contains(&port), "personal port {port} in {ports:?}");
    }
    let _custom = ScopedEnv::set("ANGEL_SCAN_PORTS", "9000, 9001");
    assert_eq!(scan_ports(), vec![9000, 9001]);
}

#[test]
fn fleet_network_capabilities_are_opt_in() {
    let _guard = env_lock();
    let _scan = ScopedEnv::unset("ANGEL_SCAN");
    let _tailnet = ScopedEnv::unset("ANGEL_TAILNET_RESOLVE");
    let _hydra_read = ScopedEnv::unset("ANGEL_HYDRA_DISCOVER");
    let _hydra_write = ScopedEnv::unset("ANGEL_HYDRA_PUBLISH");

    assert!(!fleet_scan_enabled());
    assert!(!tailnet_resolution_enabled());
    assert!(!hydra_discovery_enabled());
    assert!(!hydra_publish_enabled());
    assert!(tailnet_hosts().is_empty());
    assert!(hydra_chat_targets().is_empty());
    assert!(scan_fleet().is_empty());

    let _scan_on = ScopedEnv::set("ANGEL_SCAN", "1");
    let _tailnet_on = ScopedEnv::set("ANGEL_TAILNET_RESOLVE", "true");
    let _hydra_read_on = ScopedEnv::set("ANGEL_HYDRA_DISCOVER", "yes");
    let _hydra_write_on = ScopedEnv::set("ANGEL_HYDRA_PUBLISH", "on");
    assert!(fleet_scan_enabled());
    assert!(tailnet_resolution_enabled());
    assert!(hydra_discovery_enabled());
    assert!(hydra_publish_enabled());
}

#[test]
fn private_host_detection_handles_ipv6_and_pool_sizes_for_swarm_waves() {
    assert!(is_private_host("http://[::1]:8000/v1"));
    assert!(is_private_host("http://[fd00::1234]:8000/v1"));
    assert!(!is_private_host("https://[2606:4700:4700::1111]:443/v1"));
    assert!(is_private_host("http://100.64.0.3:8000/v1"));
    assert!(!is_private_host("https://api.deepseek.com/v1"));

    let _guard = env_lock();
    let saved = std::env::var_os("ANGEL_HTTP_IDLE_CONNECTIONS");
    unsafe { std::env::remove_var("ANGEL_HTTP_IDLE_CONNECTIONS") };
    assert_eq!(idle_connections_per_host("http://100.64.0.3:8000/v1"), 96);
    assert_eq!(idle_connections_per_host("https://api.deepseek.com/v1"), 16);
    unsafe { std::env::set_var("ANGEL_HTTP_IDLE_CONNECTIONS", "80") };
    assert_eq!(idle_connections_per_host("http://100.64.0.3:8000/v1"), 80);
    unsafe { std::env::set_var("ANGEL_HTTP_IDLE_CONNECTIONS", "9999") };
    assert_eq!(idle_connections_per_host("http://100.64.0.3:8000/v1"), 512);
    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_HTTP_IDLE_CONNECTIONS", v) },
        None => unsafe { std::env::remove_var("ANGEL_HTTP_IDLE_CONNECTIONS") },
    }
}

#[test]
fn fleet_scan_thread_count_is_bounded() {
    let _guard = env_lock();
    let saved = std::env::var_os("ANGEL_SCAN_CONCURRENCY");
    unsafe { std::env::remove_var("ANGEL_SCAN_CONCURRENCY") };
    assert_eq!(scan_concurrency(0), 0);
    assert_eq!(scan_concurrency(4), 4);
    assert_eq!(scan_concurrency(400), 32);
    unsafe { std::env::set_var("ANGEL_SCAN_CONCURRENCY", "80") };
    assert_eq!(scan_concurrency(400), 80);
    unsafe { std::env::set_var("ANGEL_SCAN_CONCURRENCY", "9999") };
    assert_eq!(scan_concurrency(400), 256);
    match saved {
        Some(v) => unsafe { std::env::set_var("ANGEL_SCAN_CONCURRENCY", v) },
        None => unsafe { std::env::remove_var("ANGEL_SCAN_CONCURRENCY") },
    }
}

#[test]
fn model_serving_exclusion_policy_is_explicit_and_exact() {
    let _guard = env_lock();
    let _legacy = ScopedEnv::unset("ANGEL_ATLAS_MODEL_SERVING");
    let _excluded = ScopedEnv::unset("ANGEL_MODEL_SERVING_EXCLUDE_HOSTS");

    assert!(model_serving_target_allowed("turbo", "192.0.2.4"));
    assert!(model_serving_target_allowed("atlas", "192.0.2.2"));
    assert!(model_serving_target_allowed("atlas-1", "192.0.2.3"));
    assert!(model_serving_target_allowed("atlas-10", "192.0.2.4"));
    assert!(model_serving_target_allowed("custom", "192.0.2.2"));

    let _excluded = ScopedEnv::set("ANGEL_MODEL_SERVING_EXCLUDE_HOSTS", " Atlas , 192.0.2.3 ");
    assert!(!model_serving_target_allowed("atlas", "192.0.2.2"));
    assert!(!model_serving_target_allowed("other", "192.0.2.3"));
    assert!(model_serving_target_allowed("atlas-1", "192.0.2.4"));
    assert!(model_serving_target_allowed("atlas-10", "192.0.2.5"));

    let _legacy_enabled = ScopedEnv::set("ANGEL_ATLAS_MODEL_SERVING", "1");
    assert!(!model_serving_target_allowed("atlas", "192.0.2.2"));
}

#[test]
fn parse_params_picks_largest_b_token() {
    assert_eq!(parse_param_billions("Qwen3.6-27B-MTP-pi-tune"), Some(27.0));
    assert_eq!(parse_param_billions("siq-1-35b-turbo"), Some(35.0));
    assert_eq!(parse_param_billions("deepseek-r1-14b"), Some(14.0));
    assert_eq!(parse_param_billions("gemma4"), None);
    assert_eq!(parse_param_billions("nvfp4_model"), None);
}

#[test]
fn smartness_ranks_bigger_and_swarm_higher() {
    let gpubox = model_smartness("Qwen3.6-27B", Some(27_320_697_856), false);
    let swarm = model_smartness("gemma4", None, true);
    let coder = model_smartness("qwopus-coder", None, false);
    assert!(swarm > gpubox, "swarm(26B×1.5) should top gpubox(27B)");
    assert!(gpubox > coder, "a sized 27B should top an unsized coder");
}

#[test]
fn short_label_strips_path_and_ext() {
    assert_eq!(
        short_model_label("/home/x/qworld/nvfp4_model"),
        "nvfp4_model"
    );
    assert_eq!(short_model_label("Foo.GGUF"), "foo");
    assert!(short_model_label("Qwen3.6-27B-MTP-pi-tune-Q4_K_M.gguf").len() <= 24);
}

#[test]
fn short_label_truncates_non_ascii_on_char_boundary() {
    let label = short_model_label("aaaaaaaaaaaaaaaaaaaaaaaើ-tail.gguf");
    assert_eq!(label, "aaaaaaaaaaaaaaaaaaaaaaa");
}

#[test]
fn anthropic_opus_55_seat_uses_the_env_key_and_stays_explicit() {
    let _guard = env_lock();
    let _clubs = ScopedEnv::set("ANGEL_API_CLUBS", "anthropic");
    let _angel_key = ScopedEnv::unset("ANGEL_ANTHROPIC_KEY");
    let _key = ScopedEnv::set("ANTHROPIC_API_KEY", "sk-ant-test");
    let _model = ScopedEnv::unset("ANGEL_ANTHROPIC_MODEL");
    let _url = ScopedEnv::unset("ANGEL_ANTHROPIC_URL");

    assert_eq!(
        static_model_window("claude-opus-5-5"),
        Some((1_000_000, true))
    );
    let links = optional_anthropic_http_clubs();
    let routes = links
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        routes,
        vec![
            ("anthropic", "claude-sonnet-5-5".to_string()),
            ("claude-opus-5-5", "claude-opus-5-5".to_string()),
        ]
    );

    let mut meta = Vec::new();
    let mut agents = vec![direct_sota_agent(0, &links, &mut meta)];
    assert!(
        meta.is_empty(),
        "Anthropic seats are chosen by name, never auto-elected"
    );
    assert_eq!(resolve_driver(&mut agents, "opus"), Some(0));
    assert_eq!(agents[0].active, 1);
    assert_eq!(agents[0].slots[1].club.label(), "claude-opus-5-5");
    assert_eq!(resolve_driver(&mut agents, "opus 5.5"), Some(0));
    assert_eq!(agents[0].active, 1);
    assert_eq!(resolve_driver(&mut agents, "claude-opus-5.5"), Some(0));
    assert_eq!(resolve_driver(&mut agents, "anthropic"), Some(0));
    assert_eq!(agents[0].active, 0);
    assert_eq!(agents[0].slots[0].club.label(), "claude-sonnet-5-5");

    let _pinned = ScopedEnv::set("ANGEL_ANTHROPIC_MODEL", "claude-opus-5-5");
    let pinned = optional_anthropic_http_clubs();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].0, "anthropic");
    assert_eq!(
        pinned[0].1.model_identity().as_deref(),
        Some("claude-opus-5-5")
    );
    let mut pinned_agents = vec![direct_sota_agent(0, &pinned, &mut Vec::new())];
    assert_eq!(resolve_driver(&mut pinned_agents, "opus-5.5"), Some(0));
    assert_eq!(pinned_agents[0].slots[0].club.label(), "claude-opus-5-5");
    drop(_pinned);

    {
        let _hidden = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
        assert!(optional_anthropic_http_clubs().is_empty());
    }
    {
        let _no_key = ScopedEnv::unset("ANTHROPIC_API_KEY");
        assert!(optional_anthropic_http_clubs().is_empty());
    }
}

#[test]
fn longcat_is_sota_and_driver_resolvable_by_model_label() {
    assert!(is_sota_label("LongCat-2.0"));

    let mut agents = vec![Agent {
        name: "sota".to_string(),
        slots: vec![Slot {
            label: "longcat".to_string(),
            club: Arc::new(LabelClub("LongCat-2.0")),
            available: Arc::new(AtomicBool::new(true)),
        }],
        active: 0,
    }];
    assert_eq!(resolve_driver(&mut agents, "longcat"), Some(0));
    assert_eq!(resolve_driver(&mut agents, "LongCat-2.0"), Some(0));
}

#[test]
fn one_sota_link_remains_a_directly_resolvable_driver() {
    let available = Arc::new(AtomicBool::new(true));
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![(
        "longcat".to_string(),
        Arc::new(LabelClub("LongCat-2.0")),
        Arc::clone(&available),
    )];
    let mut meta = Vec::new();
    let mut agents = vec![direct_sota_agent(0, &links, &mut meta)];

    assert_eq!(resolve_driver(&mut agents, "longcat"), Some(0));
    assert_eq!(
        agents[0].slots[agents[0].active].club.label(),
        "LongCat-2.0"
    );
    assert_eq!(meta.len(), 1);
    assert!(meta[0].available.load(Ordering::Relaxed));
}

#[test]
fn longcat_scores_above_local_fleet_for_auto_driver() {
    assert!(model_smartness("LongCat-2.0", None, false) > model_smartness("gemma4", None, true));
    assert!(
        model_smartness("LongCat-2.0", None, false) > model_smartness("Qwen3.6-27B", None, false)
    );
}

#[test]
fn zai_key_defaults_glm_to_zai_coding_endpoint() {
    let _guard = env_lock();
    for key in [
        "ANGEL_GLM_KEY",
        "GLM_API_KEY",
        "ZAI_API_KEY",
        "ZHIPU_API_KEY",
        "BIGMODEL_API_KEY",
    ] {
        unsafe { std::env::remove_var(key) };
    }
    unsafe { std::env::set_var("ZAI_API_KEY", "test-key") };
    assert_eq!(default_glm_url(), "https://api.z.ai/api/coding/paas/v4");
    unsafe { std::env::remove_var("ZAI_API_KEY") };
}

#[test]
fn explicit_glm_provider_url_selects_its_provider_specific_key_first() {
    let _guard = env_lock();
    let _angel = ScopedEnv::set("ANGEL_GLM_KEY", "stale-generic");
    let _zai = ScopedEnv::set("ZAI_API_KEY", "live-zai");
    let _zhipu = ScopedEnv::set("ZHIPU_API_KEY", "live-zhipu");

    assert_eq!(
        env_first(glm_key_env_order("https://api.z.ai/api/coding/paas/v4")).as_deref(),
        Some("live-zai")
    );
    assert_eq!(
        env_first(glm_key_env_order("https://open.bigmodel.cn/api/paas/v4")).as_deref(),
        Some("live-zhipu")
    );
    assert_eq!(
        env_first(glm_key_env_order("http://127.0.0.1:8000/v1")).as_deref(),
        Some("stale-generic")
    );
}

#[test]
#[ignore = "live Z.ai TLS trust probe; run explicitly during provider incidents"]
fn zai_https_handshake_uses_the_host_trust_store() {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(10))
        .build();
    match agent
        .get("https://api.z.ai/api/coding/paas/v4/models")
        .call()
    {
        Ok(_) | Err(ureq::Error::Status(_, _)) => {}
        Err(ureq::Error::Transport(error)) => {
            panic!("Z.ai TLS transport failed before HTTP status: {error}")
        }
    }
}

#[test]
#[ignore = "live, metered GLM completion/tool-call probe; run explicitly during provider incidents"]
fn live_glm_models_stream_and_call_tools_through_http_club() {
    fn local_env_value(name: &str) -> Option<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.angel.env");
        let contents = std::fs::read_to_string(path).ok()?;
        contents.lines().find_map(|line| {
            let line = line.trim().strip_prefix("export ").unwrap_or(line.trim());
            let (key, value) = line.split_once('=')?;
            if key.trim() != name {
                return None;
            }
            let value = value.trim();
            Some(
                value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .or_else(|| {
                        value
                            .strip_prefix('\'')
                            .and_then(|value| value.strip_suffix('\''))
                    })
                    .unwrap_or(value)
                    .to_string(),
            )
        })
    }

    let key = local_env_value("ANGEL_GLM_KEY")
        .filter(|value| !value.contains("${"))
        .or_else(|| local_env_value("ZAI_API_KEY"))
        .or_else(|| {
            std::env::var("ZAI_API_KEY")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .expect(
            "live GLM probe needs ANGEL_GLM_KEY or ZAI_API_KEY in .angel.env or the environment",
        );
    let url = local_env_value("ANGEL_GLM_URL")
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
        .unwrap_or_else(|| "https://api.z.ai/api/coding/paas/v4".to_string());
    let cancel = AtomicBool::new(false);
    let tool = ToolDef {
        name: "angel_live_probe".to_string(),
        description: "Record one provider transport health probe.".to_string(),
        params: serde_json::json!({
            "type": "object",
            "properties": { "value": { "type": "string" } },
            "required": ["value"],
            "additionalProperties": false
        }),
    };

    for model in ["glm-5.3", "glm-5.4", "glm-5.3-flash"] {
        let club = HttpClub::new("glm", &url, model, Some(key.clone()));
        let started = Instant::now();
        let mut first_delta = None;
        let mut first_content = None;
        let mut streamed = String::new();
        let reply = club
            .chat_streaming_with_effort(
                &[ChatMsg::user(
                    "Reply with exactly ANGEL_GLM_LIVE_OK and no other text.",
                )],
                &[],
                Some("high"),
                &cancel,
                &mut |delta| {
                    let elapsed = started.elapsed();
                    first_delta.get_or_insert(elapsed);
                    if let StreamDelta::Content(text) = delta {
                        first_content.get_or_insert(elapsed);
                        streamed.push_str(text);
                    }
                },
            )
            .unwrap_or_else(|error| panic!("{model} streaming completion failed: {error}"));
        let total = started.elapsed();
        let text = match reply {
            ClubReply::Text(text) => text,
            ClubReply::Calls(_) => panic!("{model} returned a tool call for a tool-less probe"),
        };
        assert!(
            text.contains("ANGEL_GLM_LIVE_OK") && streamed.contains("ANGEL_GLM_LIVE_OK"),
            "{model} did not stream the expected marker"
        );
        eprintln!(
            "LIVE_GLM model={model} case=text first_delta_ms={} first_content_ms={} total_ms={}",
            first_delta.expect("stream emitted no delta").as_millis(),
            first_content
                .expect("stream emitted no content")
                .as_millis(),
            total.as_millis()
        );

        let started = Instant::now();
        let mut first_delta = None;
        let reply = club
            .chat_streaming_with_effort(
                &[ChatMsg::user(
                    "Call angel_live_probe exactly once with value set to ping. Do not answer in prose.",
                )],
                std::slice::from_ref(&tool),
                Some("high"),
                &cancel,
                &mut |_| {
                    first_delta.get_or_insert(started.elapsed());
                },
            )
            .unwrap_or_else(|error| panic!("{model} streaming tool call failed: {error}"));
        let total = started.elapsed();
        let calls = match reply {
            ClubReply::Calls(calls) => calls,
            ClubReply::Text(_) => panic!("{model} answered in prose instead of calling the tool"),
        };
        assert_eq!(calls.len(), 1, "{model} emitted the wrong call count");
        assert_eq!(calls[0].name, "angel_live_probe");
        assert_eq!(calls[0].args["value"], "ping");
        eprintln!(
            "LIVE_GLM model={model} case=tool first_delta_ms={} total_ms={}",
            first_delta
                .map(|elapsed| elapsed.as_millis().to_string())
                .unwrap_or_else(|| "none".to_string()),
            total.as_millis()
        );
    }
}

#[test]
#[ignore = "live, metered end-to-end GLM task-mode probe; requires the release binary"]
fn live_glm_53_and_flash_complete_a_real_harness_tool_turn() {
    fn local_env_value(name: &str) -> Option<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.angel.env");
        let contents = std::fs::read_to_string(path).ok()?;
        contents.lines().find_map(|line| {
            let line = line.trim().strip_prefix("export ").unwrap_or(line.trim());
            let (key, value) = line.split_once('=')?;
            if key.trim() != name {
                return None;
            }
            let value = value.trim();
            Some(
                value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .or_else(|| {
                        value
                            .strip_prefix('\'')
                            .and_then(|value| value.strip_suffix('\''))
                    })
                    .unwrap_or(value)
                    .to_string(),
            )
        })
    }

    let key = local_env_value("ANGEL_GLM_KEY")
        .filter(|value| !value.contains("${"))
        .or_else(|| local_env_value("ZAI_API_KEY"))
        .expect("live GLM probe needs ANGEL_GLM_KEY or ZAI_API_KEY in .angel.env");
    let url = local_env_value("ANGEL_GLM_URL")
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
        .unwrap_or_else(|| "https://api.z.ai/api/coding/paas/v4".to_string());
    let binary = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/angel");
    assert!(
        binary.is_file(),
        "build the release binary before the live harness probe"
    );

    for (driver, configured_model) in [("glm", "glm-5.3"), ("glm-5.3-flash", "glm-5.3")] {
        let root = std::env::temp_dir().join(format!(
            "angel-glm-harness-probe-{}-{}",
            std::process::id(),
            driver
        ));
        let sessions = root.join("sessions");
        std::fs::create_dir_all(&sessions).expect("create live harness probe workspace");
        let started = Instant::now();
        let output = std::process::Command::new(&binary)
            .args([
                "--task-json",
                "--workspace",
                root.to_str().expect("UTF-8 probe path"),
                "--max-hops",
                "4",
                "--deadline-secs",
                "90",
                "You must use the shell tool exactly once to run `printf ANGEL_HARNESS_TOOL_OK` in the workspace. Observe its output, then answer with ANGEL_HARNESS_GLM_OK.",
            ])
            .env("ANGEL_DRIVER", driver)
            .env("ANGEL_GLM_MODEL", configured_model)
            .env("ANGEL_GLM_KEY", &key)
            .env("ANGEL_GLM_URL", &url)
            .env("ANGEL_REASONING_EFFORT", "high")
            .env("ANGEL_SOTA_MOA_GROK_RESEARCH", "0")
            .env("ANGEL_GROK_RESEARCH", "0")
            .env("ANGEL_SESSION_DIR", &sessions)
            .output()
            .unwrap_or_else(|error| panic!("failed to launch {driver} harness probe: {error}"));
        let elapsed = started.elapsed();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "{driver} harness probe exited {:?}: {stderr}",
            output.status.code()
        );
        assert!(
            stdout.contains("ANGEL_HARNESS_GLM_OK"),
            "{driver} harness probe completed without the requested final marker: {stdout}"
        );
        assert!(
            stdout.contains("ANGEL_HARNESS_TOOL_OK"),
            "{driver} harness probe did not record the shell result: {stdout}"
        );
        eprintln!(
            "LIVE_GLM_HARNESS driver={driver} exit={} total_ms={}",
            output.status.code().unwrap_or(-1),
            elapsed.as_millis()
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
#[ignore = "live, metered end-to-end Grok OAuth task-mode probe; requires the release binary"]
fn live_grok_oauth_http_completes_a_real_harness_tool_turn() {
    let binary = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/angel");
    assert!(
        binary.is_file(),
        "build the release binary before the live harness probe"
    );
    let auth = std::env::var("ANGEL_GROK_OAUTH_FILE")
        .ok()
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|home| std::path::PathBuf::from(home).join(".grok/auth.json"))
        })
        .expect("live Grok probe needs HOME or ANGEL_GROK_OAUTH_FILE");
    assert!(
        auth.is_file(),
        "live Grok probe needs ~/.grok/auth.json from `grok login --oauth`"
    );

    let root =
        std::env::temp_dir().join(format!("angel-grok-harness-probe-{}", std::process::id()));
    let sessions = root.join("sessions");
    std::fs::create_dir_all(&sessions).expect("create live Grok harness probe workspace");
    let started = Instant::now();
    let output = std::process::Command::new(&binary)
        .args([
            "--task-json",
            "--workspace",
            root.to_str().expect("UTF-8 probe path"),
            "--max-hops",
            "4",
            "--deadline-secs",
            "90",
            "You must use the shell tool exactly once to run `printf ANGEL_HARNESS_TOOL_OK > grok-tool-ok.txt` in the workspace. Then answer with ANGEL_HARNESS_GROK_OK.",
        ])
        .env("ANGEL_DRIVER", "grok")
        .env("ANGEL_GROK_MODEL", "grok-4.6")
        .env("ANGEL_GROK_REASONING_EFFORT", "low")
        .env("ANGEL_GROK_RESEARCH", "0")
        .env("ANGEL_SOTA_MOA_GROK_RESEARCH", "0")
        .env("ANGEL_SESSION_DIR", &sessions)
        .output()
        .unwrap_or_else(|error| panic!("failed to launch grok harness probe: {error}"));
    let elapsed = started.elapsed();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "grok harness probe exited {:?}: {stderr}",
        output.status.code()
    );
    assert!(
        stdout.contains("ANGEL_HARNESS_GROK_OK"),
        "grok harness probe completed without the requested final marker: {stdout}"
    );
    let receipt = root.join("grok-tool-ok.txt");
    let tool_body = std::fs::read_to_string(&receipt).unwrap_or_default();
    assert!(
        tool_body.contains("ANGEL_HARNESS_TOOL_OK"),
        "grok harness probe did not write the shell receipt ({receipt:?}): {stdout}\n{stderr}"
    );
    eprintln!(
        "LIVE_GROK_HARNESS driver=grok exit={} total_ms={}",
        output.status.code().unwrap_or(-1),
        elapsed.as_millis()
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bigmodel_style_keys_keep_bigmodel_glm_endpoint() {
    let _guard = env_lock();
    for key in [
        "ANGEL_GLM_KEY",
        "GLM_API_KEY",
        "ZAI_API_KEY",
        "ZHIPU_API_KEY",
        "BIGMODEL_API_KEY",
    ] {
        unsafe { std::env::remove_var(key) };
    }
    unsafe { std::env::set_var("BIGMODEL_API_KEY", "test-key") };
    assert_eq!(default_glm_url(), "https://open.bigmodel.cn/api/paas/v4");
    unsafe { std::env::remove_var("BIGMODEL_API_KEY") };
}

#[test]
fn glm_catalog_lists_current_and_previous_models_without_duplicates() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
    let _key = ScopedEnv::set("ANGEL_GLM_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_GLM_MODEL");
    let _fallback_model = ScopedEnv::unset("GLM_MODEL");

    assert_eq!(
        GLM_API_MODEL_OPTIONS,
        &["glm-5.3", "glm-5.4", "glm-5.3-flash", "glm-5.2"]
    );
    assert_eq!(resolve_glm_model_alias("glm-flash"), "glm-5.3-flash");
    assert_eq!(resolve_glm_model_alias("GLM-5.3-Flash"), "glm-5.3-flash");
    assert_eq!(
        resolve_glm_model_alias("private/glm-next"),
        "private/glm-next"
    );
    assert_eq!(
        resolve_glm_model_alias("glm-5.4"),
        "glm-5.4",
        "the newest model needs no alias: its id passes through as sent"
    );
    for model in GLM_API_MODEL_OPTIONS {
        assert_eq!(
            static_model_window(model),
            Some((1_000_000, true)),
            "{model}"
        );
    }
    let links = optional_glm_http_clubs();
    let routes = links
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        routes,
        vec![
            ("glm", "glm-5.3".to_string()),
            ("glm-5.4", "glm-5.4".to_string()),
            ("glm-5.3-flash", "glm-5.3-flash".to_string()),
            ("glm-5.2", "glm-5.2".to_string()),
        ]
    );

    unsafe { std::env::set_var("ANGEL_GLM_MODEL", "glm-5.2") };
    let pinned = optional_glm_http_clubs();
    assert_eq!(pinned.len(), 4);
    assert_eq!(pinned[0].0, "glm");
    assert_eq!(pinned[0].1.model_identity().as_deref(), Some("glm-5.2"));
    assert_eq!(pinned[1].0, "glm-5.3");
    assert_eq!(pinned[1].1.model_identity().as_deref(), Some("glm-5.3"));
    assert_eq!(pinned[2].0, "glm-5.4");
    assert_eq!(pinned[2].1.model_identity().as_deref(), Some("glm-5.4"));
    assert_eq!(pinned[3].0, "glm-5.3-flash");
    assert_eq!(
        pinned[3].1.model_identity().as_deref(),
        Some("glm-5.3-flash")
    );

    unsafe { std::env::set_var("ANGEL_GLM_MODEL", "glm-flash") };
    let flash_pin = optional_glm_http_clubs();
    assert_eq!(flash_pin.len(), 4);
    assert_eq!(flash_pin[0].0, "glm");
    assert_eq!(flash_pin[0].1.label(), "glm-5.3-flash");
    assert_eq!(
        flash_pin[0].1.model_identity().as_deref(),
        Some("glm-5.3-flash")
    );
    assert_eq!(flash_pin[1].0, "glm-5.3");
    assert_eq!(flash_pin[2].0, "glm-5.4");
    assert_eq!(flash_pin[3].0, "glm-5.2");

    unsafe { std::env::set_var("ANGEL_GLM_MODEL", "glm-5.4") };
    let newest_pin = optional_glm_http_clubs();
    let pinned_routes = newest_pin
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        pinned_routes,
        vec![
            ("glm", "glm-5.4".to_string()),
            ("glm-5.3", "glm-5.3".to_string()),
            ("glm-5.3-flash", "glm-5.3-flash".to_string()),
            ("glm-5.2", "glm-5.2".to_string()),
        ],
        "a glm-5.4 pin de-duplicates from its catalog sibling: one route carries it, not two"
    );
}

#[test]
fn kimi_code_plan_catalog_serves_its_own_k3_1_ids() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "kimi");
    let _key = ScopedEnv::set("ANGEL_KIMI_KEY", "test-key");
    let _url = ScopedEnv::set("ANGEL_KIMI_URL", "https://api.kimi.ai/coding/v1");
    let _model = ScopedEnv::set("ANGEL_KIMI_MODEL", "k3");
    let _kimi_model = ScopedEnv::unset("KIMI_MODEL");
    let _moonshot_model = ScopedEnv::unset("MOONSHOT_MODEL");

    assert!(is_kimi_code_url("https://api.kimi.com/coding/v1"));
    assert!(!is_kimi_code_url("https://api.moonshot.ai/v1"));
    assert_eq!(resolve_kimi_model_alias_for("k3.1", true), "k3.1-pro");
    assert_eq!(resolve_kimi_model_alias_for("kimi-k3.1", true), "k3.1-pro");
    assert_eq!(resolve_kimi_model_alias_for("kimi-k3", true), "k3");
    assert_eq!(static_model_window("k3.1-pro"), Some((1_048_576, true)));
    let routes = optional_kimi_http_clubs()
        .iter()
        .map(|(alias, club, _)| (alias.clone(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        routes,
        vec![
            ("kimi".to_string(), "k3".to_string()),
            ("k3.1-pro".to_string(), "k3.1-pro".to_string()),
            ("k3.1-pro-highspeed".to_string(), "k3.1-pro-highspeed".to_string()),
        ]
    );
    unsafe { std::env::set_var("ANGEL_KIMI_MODEL", "kimi-k3.1") };
    let pinned = optional_kimi_http_clubs();
    assert_eq!(pinned[0].1.model_identity().as_deref(), Some("k3.1-pro"));
}

#[test]
fn kimi_catalog_lists_current_and_new_models_without_duplicates() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "kimi");
    let _key = ScopedEnv::set("ANGEL_KIMI_KEY", "test-key");
    let _model = ScopedEnv::unset("ANGEL_KIMI_MODEL");
    let _kimi_model = ScopedEnv::unset("KIMI_MODEL");
    let _moonshot_model = ScopedEnv::unset("MOONSHOT_MODEL");
    let _url = ScopedEnv::unset("ANGEL_KIMI_URL");
    let _kimi_url = ScopedEnv::unset("KIMI_API_URL");
    let _moonshot_url = ScopedEnv::unset("MOONSHOT_API_URL");

    assert_eq!(KIMI_API_MODEL_OPTIONS, &["kimi-k3", "kimi-k3.1"]);
    assert_eq!(resolve_kimi_model_alias("k3.1"), "kimi-k3.1");
    assert_eq!(resolve_kimi_model_alias("Kimi-K3.1"), "kimi-k3.1");
    assert_eq!(resolve_kimi_model_alias("k3"), "k3");
    assert_eq!(resolve_kimi_model_alias("kimi-k3"), "kimi-k3");
    assert_eq!(
        resolve_kimi_model_alias("private/kimi-next"),
        "private/kimi-next"
    );
    assert_eq!(static_model_window("kimi-k3.1"), Some((1_048_576, true)));
    let links = optional_kimi_http_clubs();
    let routes = links
        .iter()
        .map(|(alias, club, _)| (alias.as_str(), club.model_identity().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(
        routes,
        vec![
            ("kimi", "kimi-k3".to_string()),
            ("kimi-k3.1", "kimi-k3.1".to_string()),
        ]
    );

    unsafe { std::env::set_var("ANGEL_KIMI_MODEL", "kimi-k3.1") };
    let pinned = optional_kimi_http_clubs();
    assert_eq!(pinned.len(), 2);
    assert_eq!(pinned[0].0, "kimi");
    assert_eq!(pinned[0].1.model_identity().as_deref(), Some("kimi-k3.1"));
    assert_eq!(pinned[1].0, "kimi-k3");
    assert_eq!(pinned[1].1.model_identity().as_deref(), Some("kimi-k3"));

    unsafe { std::env::set_var("ANGEL_KIMI_MODEL", "k3.1") };
    let nickname = optional_kimi_http_clubs();
    assert_eq!(nickname.len(), 2);
    assert_eq!(nickname[0].0, "kimi");
    assert_eq!(nickname[0].1.model_identity().as_deref(), Some("kimi-k3.1"));
    assert_eq!(nickname[0].1.label(), "kimi-k3.1");
    assert_eq!(nickname[1].0, "kimi-k3");
}

#[test]
fn sota_moa_judge_defaults_to_codex_oauth_before_longcat() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "longcat".to_string(),
            Arc::new(LabelClub("LongCat-2.0")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "codex-run".to_string(),
            Arc::new(LabelClub("openai")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let judge = pick_sota_role(&links, "ANGEL_SOTA_MOA_JUDGE_CLUB", &baseline_preferences().standard);
    assert_eq!(judge.label(), "openai");
}

#[test]
fn sota_moa_strict_routes_remove_the_cross_seat_failover_bench() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "glm".to_string(),
            Arc::new(LabelClub("glm-5.3-flash")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "openai".to_string(),
            Arc::new(LabelClub("openai")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];

    assert_eq!(sota_moa_fallbacks(false, &links, &links).len(), 2);
    let _strict = ScopedEnv::set("ANGEL_SOTA_MOA_STRICT_ROUTES", "1");
    assert!(sota_moa_fallbacks(false, &links, &links).is_empty());
}

#[test]
fn sota_moa_verify_defaults_to_codex_oauth_before_longcat() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "deepseek".to_string(),
            Arc::new(LabelClub("deepseek-v4-pro")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "kimi".to_string(),
            Arc::new(LabelClub("kimi-k3")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "longcat".to_string(),
            Arc::new(LabelClub("longcat")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "codex-run".to_string(),
            Arc::new(LabelClub("openai")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let verify = pick_sota_role(&links, "ANGEL_SOTA_MOA_VERIFY_CLUB", &baseline_preferences().standard);
    assert_eq!(verify.label(), "openai");
}

#[test]
fn cheap_moa_pool_excludes_metered_frontier_links_and_routes_expected_roles() {
    let _guard = env_lock();
    let keys = [
        "ANGEL_SOTA_MOA_PROPOSE_CLUB",
        "ANGEL_SOTA_MOA_JUDGE_CLUB",
        "ANGEL_SOTA_MOA_VERIFY_CLUB",
        "ANGEL_SOTA_MOA_AGG_CLUB",
    ];
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "codex-run".to_string(),
            Arc::new(LabelClub("openai")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "deepseek".to_string(),
            Arc::new(LabelClub("deepseek-v4-pro")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "kimi".to_string(),
            Arc::new(LabelClub("kimi-k3")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "longcat".to_string(),
            Arc::new(LabelClub("longcat")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "openrouter".to_string(),
            Arc::new(LabelClub("tencent/hy3:free")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let cheap = ordered_cheap_links(&links);
    assert_eq!(
        cheap
            .iter()
            .map(|(alias, _, _)| alias.as_str())
            .collect::<Vec<_>>(),
        vec!["openrouter", "longcat"]
    );
    assert_eq!(
        pick_sota_role(&cheap, keys[0], &baseline_preferences().cheap_propose).label(),
        "longcat"
    );
    assert_eq!(
        pick_sota_role(&cheap, keys[1], &baseline_preferences().cheap_judge).label(),
        "longcat"
    );
    assert_eq!(
        pick_sota_role(&cheap, keys[2], &baseline_preferences().cheap_verify).label(),
        "tencent/hy3:free"
    );
    assert_eq!(
        pick_sota_role(&cheap, keys[3], &baseline_preferences().cheap_aggregate).label(),
        "longcat"
    );
}

#[test]
fn sota_moa_extra_proposers_are_opt_in() {
    let _guard = env_lock();
    let key = "ANGEL_SOTA_MOA_EXTRA_PROPOSERS";
    let _scrub = scrub_sota_moa_env();
    let breadth: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "glm-5.3".to_string(),
            Arc::new(LabelClub("glm-5.3")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "kimi".to_string(),
            Arc::new(LabelClub("kimi-k3")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    assert!(
        extra_sota_proposers(&breadth).is_empty(),
        "no default extras"
    );

    unsafe { std::env::set_var(key, "glm-5.3") };
    let extras = extra_sota_proposers(&breadth);
    assert_eq!(extras.len(), 1);
    assert_eq!(extras[0].0.label(), "glm-5.3");

    unsafe { std::env::set_var(key, "none") };
    assert!(extra_sota_proposers(&breadth).is_empty());
}

#[test]
fn cheap_moa_link_allowlist_can_hard_pin_longcat_only() {
    let _guard = env_lock();
    let keys = [
        "ANGEL_SOTA_MOA_COST_PROFILE",
        "ANGEL_SOTA_MOA_CHEAP_LINKS",
        "ANGEL_SOTA_MOA_EXTRA_PROPOSERS",
    ];
    let _scrub = scrub_sota_moa_env();
    unsafe { std::env::set_var(keys[0], "cheap") };
    unsafe { std::env::set_var(keys[1], "longcat") };
    unsafe { std::env::set_var(keys[2], "glm-5.3") };
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "glm-5.3".to_string(),
            Arc::new(LabelClub("glm-5.3")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "openrouter".to_string(),
            Arc::new(LabelClub("tencent/hy3:free")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "longcat".to_string(),
            Arc::new(LabelClub("longcat")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let cheap = ordered_cheap_links(&links);
    assert_eq!(cheap.len(), 1);
    assert_eq!(cheap[0].0, "longcat");
    assert!(extra_sota_proposers(&links[..1]).is_empty());
    assert!(
        sota_moa_club(&links[2..]).is_some(),
        "cheap homogeneous MoA permits one provider with multiple agent calls"
    );
}

#[test]
fn sota_moa_role_can_be_pinned_by_live_grok_model_name() {
    let _guard = env_lock();
    let key = "ANGEL_SOTA_MOA_AGG_CLUB";
    let _scrub = scrub_sota_moa_env();
    unsafe { std::env::set_var(key, "grok-4.5") };
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "longcat".to_string(),
            Arc::new(LabelClub("LongCat-2.0")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "grok".to_string(),
            Arc::new(LiveModelClub {
                label: "grok-research",
                model: "grok-4.5",
            }),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let agg = pick_sota_role(&links, key, &baseline_preferences().standard);
    assert_eq!(agg.label(), "grok-research");
}

#[test]
fn sota_moa_aggregate_defaults_to_smartest_link_codex_oauth() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "deepseek".to_string(),
            Arc::new(LabelClub("deepseek-v4-pro")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "codex-run".to_string(),
            Arc::new(LabelClub("openai")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "longcat".to_string(),
            Arc::new(LabelClub("longcat")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let agg = pick_sota_role(&links, "ANGEL_SOTA_MOA_AGG_CLUB", &baseline_preferences().standard);
    assert_eq!(agg.label(), "openai");
}

#[test]
fn sota_moa_aggregate_degrades_to_next_smartest_without_codex() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            "longcat".to_string(),
            Arc::new(LabelClub("longcat")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "deepseek".to_string(),
            Arc::new(LabelClub("deepseek-v4-pro")),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            "kimi".to_string(),
            Arc::new(LabelClub("kimi-k3")),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let agg = pick_sota_role(&links, "ANGEL_SOTA_MOA_AGG_CLUB", &baseline_preferences().standard);
    assert_eq!(agg.label(), "kimi-k3");
}

#[test]
fn bag_reports_sota_moa_modes_for_model_diagnostics() {
    let bag = Bag::for_render_test(&[(
        "sota",
        &[("sota-moa", true), ("deepseek", true), ("longcat", false)],
    )]);
    let status = bag.sota_moa_status();
    assert!(status.contains("available"), "{status}");
    assert!(status.contains("sota-moa"), "{status}");
    assert!(status.contains("longcat!"), "{status}");
}

#[test]
fn longcat_defaults_to_openai_v1_endpoint_and_model() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "longcat");
    for key in [
        "ANGEL_LONGCAT_KEY",
        "LONGCAT_API_KEY",
        "ANGEL_LONGCAT_URL",
        "LONGCAT_URL",
        "LONGCAT_API_URL",
        "ANGEL_LONGCAT_MODEL",
        "LONGCAT_MODEL",
    ] {
        unsafe { std::env::remove_var(key) };
    }
    unsafe { std::env::set_var("LONGCAT_API_KEY", "test-key") };
    let Some((alias, club, _)) = optional_sota_http_club(
        "longcat",
        "longcat",
        &["ANGEL_LONGCAT_URL", "LONGCAT_URL", "LONGCAT_API_URL"],
        "https://api.longcat.chat/openai/v1",
        &["ANGEL_LONGCAT_MODEL", "LONGCAT_MODEL"],
        Some("LongCat-2.0"),
        &["ANGEL_LONGCAT_KEY", "LONGCAT_API_KEY"],
    ) else {
        panic!("LONGCAT_API_KEY should configure the default LongCat link");
    };
    assert_eq!(alias, "longcat");
    assert_eq!(club.label(), "longcat");
    let http = HttpClub::new(
        "longcat",
        "https://api.longcat.chat/openai/v1/",
        "LongCat-2.0",
        Some("test-key".to_string()),
    );
    assert_eq!(
        http.chat_completions_url(),
        "https://api.longcat.chat/openai/v1/chat/completions"
    );

    unsafe { std::env::set_var("LONGCAT_URL", "https://longcat.invalid/openai/v1") };
    unsafe { std::env::set_var("LONGCAT_MODEL", "longcat-test") };
    assert!(
        optional_sota_http_club(
            "longcat",
            "longcat",
            &["ANGEL_LONGCAT_URL", "LONGCAT_URL", "LONGCAT_API_URL"],
            "https://api.longcat.chat/openai/v1",
            &["ANGEL_LONGCAT_MODEL", "LONGCAT_MODEL"],
            Some("LongCat-2.0"),
            &["ANGEL_LONGCAT_KEY", "LONGCAT_API_KEY"],
        )
        .is_some()
    );
    for key in [
        "ANGEL_LONGCAT_KEY",
        "LONGCAT_API_KEY",
        "ANGEL_LONGCAT_URL",
        "LONGCAT_URL",
        "LONGCAT_API_URL",
        "ANGEL_LONGCAT_MODEL",
        "LONGCAT_MODEL",
    ] {
        unsafe { std::env::remove_var(key) };
    }
}

#[test]
fn smartest_available_skips_dead_and_non_auto() {
    let meta = |agent, model: &str, auto, up: &Arc<AtomicBool>| SlotMeta {
        agent,
        slot: 0,
        model: model.to_string(),
        n_params: None,
        is_swarm: false,
        auto,
        available: Arc::clone(up),
    };
    let dead = Arc::new(AtomicBool::new(false));
    let live = Arc::new(AtomicBool::new(true));
    let mut agents = vec![solo("big", false), solo("tiny", true)];
    let m1 = vec![
        meta(0, "huge-70b", true, &dead),
        meta(1, "tiny-7b", true, &live),
    ];
    assert_eq!(smartest_available(&mut agents, &m1), Some(1));
    let m2 = vec![
        meta(0, "huge-70b", false, &live),
        meta(1, "tiny-7b", true, &live),
    ];
    assert_eq!(smartest_available(&mut agents, &m2), Some(1));
}

struct FlakyClub {
    up: Arc<AtomicBool>,
}
impl Club for FlakyClub {
    fn respond(&self, _prompt: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn label(&self) -> &str {
        "flaky"
    }
    fn is_available(&self) -> bool {
        self.up.load(Ordering::Relaxed)
    }
}

fn wait_until(deadline: Duration, cond: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cond()
}

#[test]
fn prober_drops_then_restores_a_club_off_the_ui_thread() {
    let up = Arc::new(AtomicBool::new(true));
    let club: Arc<dyn Club> = Arc::new(FlakyClub {
        up: Arc::clone(&up),
    });
    let bit = Arc::new(AtomicBool::new(true));
    let read = Arc::clone(&bit);
    spawn_prober(vec![(club, bit)], Duration::from_millis(20));

    std::thread::sleep(Duration::from_millis(120));
    assert!(read.load(Ordering::Relaxed), "stays available while up");

    up.store(false, Ordering::Relaxed);
    assert!(
        wait_until(Duration::from_secs(2), || !read.load(Ordering::Relaxed)),
        "prober drops a club that stops answering"
    );

    up.store(true, Ordering::Relaxed);
    assert!(
        wait_until(Duration::from_secs(2), || read.load(Ordering::Relaxed)),
        "prober restores a club that comes back"
    );
}

#[test]
fn unconfirmed_dead_box_drops_on_first_probe() {
    let up = Arc::new(AtomicBool::new(false));
    let club: Arc<dyn Club> = Arc::new(FlakyClub {
        up: Arc::clone(&up),
    });
    let bit = Arc::new(AtomicBool::new(true));
    let read = Arc::clone(&bit);
    spawn_prober(vec![(club, bit)], Duration::from_secs(10));
    assert!(
        wait_until(Duration::from_millis(500), || !read.load(Ordering::Relaxed)),
        "an unconfirmed, unreachable box must drop on the first sweep"
    );
}

#[test]
fn prober_step_corrects_unproven_seed_but_holds_confirmed() {
    let v = prober_step(false, false, 0);
    assert!(!v.available && !v.confirmed, "unproven seed drops at once");

    let v = prober_step(true, false, 3);
    assert!(v.available && v.confirmed && v.misses == 0);

    let v = prober_step(false, true, 0);
    assert!(
        v.available && v.misses == 1,
        "one miss must not drop a confirmed box"
    );
    let v = prober_step(false, true, 1);
    assert!(
        !v.available && v.misses == 2,
        "second consecutive miss drops it"
    );

    let v = prober_step(false, true, u8::MAX);
    assert!(!v.available && v.misses == u8::MAX);
}

#[test]
fn retryable_statuses_are_transient_only() {
    for code in [408, 425, 429, 500, 502, 503, 504, 529] {
        assert!(is_retryable_status(code), "{code} should retry");
    }
    for code in [200, 400, 401, 403, 404, 409, 422, 501] {
        assert!(!is_retryable_status(code), "{code} should NOT retry");
    }
}

#[test]
fn quota_exhaustion_is_distinguished_from_transient_rate_limit() {
    assert!(is_quota_exhausted(
        r#"{"error":{"code":"1310","message":"Weekly/Monthly Limit Exhausted. Your limit will reset at 2026-07-03 11:33:39"}}"#
    ));
    assert!(is_quota_exhausted(
        r#"{"error":{"message":"You have exhausted your monthly quota"}}"#
    ));
    assert!(!is_quota_exhausted(
        r#"{"error":{"message":"Rate limit exceeded, please try again in 3s"}}"#
    ));
    assert!(!is_quota_exhausted("Too Many Requests"));
}

#[test]
fn transient_429_uses_independent_retry_budget() {
    let _guard = env_lock();
    let _ordinary_retries = ScopedEnv::set("ANGEL_HTTP_RETRIES", "1");
    let _rate_retries = ScopedEnv::set("ANGEL_HTTP_RATELIMIT_RETRIES", "2");
    let _rate_backoff = ScopedEnv::set("ANGEL_HTTP_RATELIMIT_BACKOFF_MS", "0");
    let _rate_cap = ScopedEnv::set("ANGEL_HTTP_RATELIMIT_BACKOFF_CAP", "0");
    let _jitter = ScopedEnv::set("ANGEL_HTTP_JITTER", "0");
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_server = Arc::clone(&hits);
    let server = std::thread::spawn(move || {
        for attempt in 0..4 {
            let Ok((mut socket, _)) = listener.accept() else {
                return;
            };
            hits_server.fetch_add(1, Ordering::SeqCst);
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request);
            let (status, body) = match attempt {
                0 => (
                    "503 Service Unavailable",
                    r#"{"error":{"message":"gateway warming"}}"#,
                ),
                1 | 2 => (
                    "429 Too Many Requests",
                    r#"{"error":{"code":"1302","message":"Rate limit reached for requests"}}"#,
                ),
                _ => (
                    "200 OK",
                    r#"{"choices":[{"message":{"role":"assistant","content":"recovered"},"finish_reason":"stop"}]}"#,
                ),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes());
            let _ = socket.flush();
        }
    });

    let club = HttpClub::new("glm", format!("http://{addr}"), "glm-5.3-flash", None);
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("the transient rate window should recover");
    server.join().unwrap();

    match reply {
        ClubReply::Text(text) => assert_eq!(text, "recovered"),
        other => panic!("expected recovered text, got {other:?}"),
    }
    assert_eq!(hits.load(Ordering::SeqCst), 4);
}

#[test]
fn quota_exhausted_429_fails_fast_without_retry() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut sock) = conn else { break };
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf);
            let body = r#"{"error":{"code":"1310","message":"Weekly/Monthly Limit Exhausted."}}"#;
            let resp = format!(
                "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes());
            let _ = sock.flush();
        }
    });

    let club = HttpClub::new("LongCat-2.0", format!("http://{addr}"), "m", None);
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("an exhausted quota is fatal, not retryable");
    assert!(err.contains("429"), "{err}");
    assert!(err.contains("Exhausted"), "{err}");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "must not retry a quota that won't reset for days"
    );

    let err2 = club
        .chat(&[ChatMsg::user("hi again")], &[])
        .expect_err("a cooling-down quota gate fails the call immediately");
    assert!(err2.contains("quota exhausted"), "{err2}");
    assert!(err2.contains("Exhausted"), "{err2}");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "the gate must short-circuit without a network request"
    );
    assert!(club.quota_cooldown().is_some());
    assert!(
        !club.is_available(),
        "an exhausted link is down for routing"
    );
}

#[test]
fn quota_error_predicate_matches_exhaustion_not_transient_429() {
    assert!(error_indicates_quota_exhausted(
        r#"HTTP 429: {"error":{"code":"1310","message":"Weekly/Monthly Limit Exhausted. Your limit will reset at 2026-07-03 11:33:39"}}"#
    ));
    assert!(error_indicates_quota_exhausted(
        "quota exhausted (cooling down, next probe in 60m): Weekly/Monthly Limit Exhausted."
    ));
    assert!(error_indicates_quota_exhausted(
        "HTTP 429: You have hit your usage limit for the week"
    ));
    assert!(!error_indicates_quota_exhausted(
        "HTTP 429: Too Many Requests"
    ));
    assert!(!error_indicates_quota_exhausted("HTTP 500: internal error"));
    assert!(!error_indicates_quota_exhausted(
        "transport error after 3 attempt(s): connection refused"
    ));
}

#[test]
fn auth_error_predicate_matches_rejected_credentials() {
    assert!(error_indicates_auth_failed(
        r#"HTTP 401: {"error":{"code":"1000","message":"身 份 验 证 失 败 。 "}}"#
    ));
    assert!(error_indicates_auth_failed(
        "HTTP 403: {\"error\":\"invalid_api_key\"}"
    ));
    assert!(error_indicates_auth_failed("HTTP 401: Unauthorized"));
    assert!(!error_indicates_auth_failed("HTTP 429: Too Many Requests"));
    assert!(!error_indicates_auth_failed("HTTP 500: internal error"));
}

#[test]
fn backoff_doubles_then_caps_without_overflow() {
    let base = Duration::from_millis(500);
    let cap = Duration::from_secs(8);
    assert_eq!(backoff_delay(base, cap, 0), Duration::from_millis(500));
    assert_eq!(backoff_delay(base, cap, 1), Duration::from_millis(1000));
    assert_eq!(backoff_delay(base, cap, 2), Duration::from_millis(2000));
    assert_eq!(backoff_delay(base, cap, 3), Duration::from_millis(4000));
    assert_eq!(backoff_delay(base, cap, 4), cap);
    assert_eq!(backoff_delay(base, cap, 5), cap);
    assert_eq!(backoff_delay(base, cap, 1000), cap);
}

#[test]
fn jittered_zero_ratio_is_identity() {
    let d = Duration::from_millis(4000);
    assert_eq!(jittered(d, 0.0), d);
    assert_eq!(jittered(d, -1.0), d);
}

#[test]
fn jittered_stays_within_equal_jitter_bounds() {
    let d = Duration::from_millis(4000);
    for _ in 0..1000 {
        let w = jittered(d, 0.5);
        assert!(
            w >= Duration::from_millis(2000) && w <= d,
            "jittered out of [2000,4000]ms bounds: {w:?}"
        );
    }
    for _ in 0..1000 {
        let w = jittered(d, 1.0);
        assert!(w <= d, "full jitter exceeded d: {w:?}");
    }
}

#[test]
fn jitter_fraction_is_in_unit_interval() {
    for _ in 0..1000 {
        let f = jitter_fraction();
        assert!((0.0..1.0).contains(&f), "fraction out of [0,1): {f}");
    }
}

struct FailClub(&'static str);
impl Club for FailClub {
    fn respond(&self, _p: &str) -> Result<String, String> {
        Err(format!("{} down", self.0))
    }
    fn label(&self) -> &str {
        self.0
    }
}
struct SpyClub(Arc<AtomicBool>);
impl Club for SpyClub {
    fn respond(&self, _p: &str) -> Result<String, String> {
        self.0.store(true, Ordering::Relaxed);
        Ok("spy".to_string())
    }
    fn label(&self) -> &str {
        "spy"
    }
}
struct PartialClub;
impl Club for PartialClub {
    fn respond(&self, _p: &str) -> Result<String, String> {
        Err("partial".to_string())
    }
    fn label(&self) -> &str {
        "partial"
    }
    fn chat_streaming(
        &self,
        _m: &[ChatMsg],
        _t: &[ToolDef],
        _c: &AtomicBool,
        on: &mut dyn FnMut(StreamDelta),
    ) -> Result<ClubReply, String> {
        on(StreamDelta::Content("half "));
        Err("died mid-stream".to_string())
    }
}

struct RouteMetaClub(Mutex<String>);
impl Club for RouteMetaClub {
    fn respond(&self, _p: &str) -> Result<String, String> {
        Ok("ok".to_string())
    }
    fn label(&self) -> &str {
        "openai"
    }
    fn model_identity(&self) -> Option<String> {
        Some("gpt-5.6-sol".to_string())
    }
    fn reasoning_effort(&self) -> Option<String> {
        self.0.lock().ok().map(|effort| effort.clone())
    }
    fn reasoning_levels(&self) -> &[String] {
        static TEST_LEVELS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        TEST_LEVELS.get_or_init(|| vec!["low".to_string(), "ultra".to_string()])
    }
    fn set_reasoning_effort(&self, requested: &str) -> Option<String> {
        let selected = self
            .reasoning_levels()
            .iter()
            .find(|level| level.eq_ignore_ascii_case(requested))?;
        *self.0.lock().ok()? = selected.clone();
        Some(selected.clone())
    }
    fn token_usage(&self) -> Option<TokenUsage> {
        Some(TokenUsage {
            turns: 2,
            last_input: 10,
            last_output: 4,
            last_reasoning: 2,
            total_input: 30,
            total_output: 9,
            total_reasoning: 5,
        })
    }
}

fn run_stream(club: &dyn Club, cancel: &AtomicBool) -> (Result<ClubReply, String>, String) {
    let mut acc = String::new();
    let r = club.chat_streaming(&[], &[], cancel, &mut |d| {
        if let StreamDelta::Content(t) = d {
            acc.push_str(t);
        }
    });
    (r, acc)
}

#[test]
fn fallback_skips_a_dead_primary() {
    let chain: Vec<Arc<dyn Club>> = vec![
        Arc::new(FailClub("beta")),
        Arc::new(PracticeClub {
            latency: Duration::ZERO,
        }),
    ];
    let fc = FallbackClub::new(chain);
    assert_eq!(fc.label(), "beta", "reports the primary label");
    let (r, _) = run_stream(&fc, &AtomicBool::new(false));
    assert!(
        matches!(r, Ok(ClubReply::Text(_))),
        "fell through to the practice swing: {r:?}"
    );
    assert_eq!(
        fc.resolved_route_identity().driver,
        "practice",
        "quality attribution must credit the backend that actually answered"
    );
}

#[test]
fn fallback_preserves_primary_route_metadata_for_the_turn_ledger() {
    let chain: Vec<Arc<dyn Club>> = vec![
        Arc::new(RouteMetaClub(Mutex::new("ultra".to_string()))),
        Arc::new(PracticeClub {
            latency: Duration::ZERO,
        }),
    ];
    let club = FallbackClub::new(chain);
    assert_eq!(club.model_identity().as_deref(), Some("gpt-5.6-sol"));
    assert_eq!(club.reasoning_effort().as_deref(), Some("ultra"));
    assert_eq!(club.reasoning_levels(), vec!["low", "ultra"]);
    assert_eq!(club.set_reasoning_effort("LOW").as_deref(), Some("low"));
    assert_eq!(club.reasoning_effort().as_deref(), Some("low"));
    assert_eq!(club.set_reasoning_effort("invented"), None);
    assert_eq!(club.reasoning_effort().as_deref(), Some("low"));
    let usage = club
        .token_usage()
        .expect("fallback usage delegates/sums chain");
    assert_eq!((usage.total_input, usage.total_output), (30, 9));
    club.respond("hi").unwrap();
    assert_eq!(
        club.resolved_route_identity(),
        RouteIdentity {
            driver: "openai".to_string(),
            model: Some("gpt-5.6-sol".to_string()),
            reasoning_effort: Some("low".to_string()),
        }
    );
}

#[test]
fn parse_reset_duration_handles_bare_and_suffixed() {
    assert_eq!(parse_reset_duration("6"), Some(Duration::from_secs(6)));
    assert_eq!(parse_reset_duration("1s"), Some(Duration::from_secs(1)));
    assert_eq!(parse_reset_duration("6m0s"), Some(Duration::from_secs(360)));
    assert_eq!(
        parse_reset_duration("1h2m3s"),
        Some(Duration::from_secs(3723))
    );
    let ms = parse_reset_duration("20ms").unwrap();
    assert!(ms >= Duration::from_millis(19) && ms <= Duration::from_millis(21));
    assert_eq!(parse_reset_duration(""), None);
    assert_eq!(parse_reset_duration("5x"), None);
    assert_eq!(parse_reset_duration("5m3"), None);
}

#[test]
fn parse_rate_limit_headers_reads_remaining_and_reset() {
    use std::collections::HashMap;
    let mut h = HashMap::new();
    h.insert(
        "x-ratelimit-remaining-requests".to_string(),
        "0".to_string(),
    );
    h.insert("x-ratelimit-reset-requests".to_string(), "2s".to_string());
    assert_eq!(
        parse_rate_limit_headers(|k| h.get(k).cloned()),
        Some((0, Duration::from_secs(2)))
    );
    let empty: HashMap<String, String> = HashMap::new();
    assert_eq!(parse_rate_limit_headers(|k| empty.get(k).cloned()), None);
    let mut h2 = HashMap::new();
    h2.insert(
        "x-ratelimit-remaining-requests".to_string(),
        "5".to_string(),
    );
    assert_eq!(
        parse_rate_limit_headers(|k| h2.get(k).cloned()),
        Some((5, Duration::from_secs(1)))
    );
}

#[test]
fn fallback_errors_when_every_club_fails() {
    let chain: Vec<Arc<dyn Club>> = vec![Arc::new(FailClub("a")), Arc::new(FailClub("b"))];
    let fc = FallbackClub::new(chain);
    let (r, _) = run_stream(&fc, &AtomicBool::new(false));
    let e = r.unwrap_err();
    assert!(
        e.contains("[b]") && e.contains("down"),
        "last error surfaces: {e}"
    );
}

#[test]
fn fallback_does_not_replay_after_tokens_emitted() {
    let spied = Arc::new(AtomicBool::new(false));
    let chain: Vec<Arc<dyn Club>> =
        vec![Arc::new(PartialClub), Arc::new(SpyClub(Arc::clone(&spied)))];
    let fc = FallbackClub::new(chain);
    let (r, acc) = run_stream(&fc, &AtomicBool::new(false));
    assert!(r.is_err(), "a half-streamed reply must not be replayed");
    assert_eq!(acc, "half ", "the partial tokens were already shown");
    assert!(
        !spied.load(Ordering::Relaxed),
        "must NOT fall through after output"
    );
}

#[test]
fn fallback_honors_cancel_without_calling_clubs() {
    let spied = Arc::new(AtomicBool::new(false));
    let chain: Vec<Arc<dyn Club>> = vec![Arc::new(SpyClub(Arc::clone(&spied)))];
    let fc = FallbackClub::new(chain);
    let cancel = AtomicBool::new(true);
    let (r, _) = run_stream(&fc, &cancel);
    assert!(r.is_err(), "cancel short-circuits");
    assert!(
        !spied.load(Ordering::Relaxed),
        "no club called once cancelled"
    );
}

struct EffortClub {
    label: &'static str,
    accepted: &'static [&'static str],
    effort: Mutex<Option<String>>,
}

impl Club for EffortClub {
    fn label(&self) -> &str {
        self.label
    }

    fn respond(&self, _p: &str) -> Result<String, String> {
        Ok("ok".to_string())
    }

    fn reasoning_effort(&self) -> Option<String> {
        self.effort.lock().ok()?.clone()
    }

    fn set_reasoning_effort(&self, requested: &str) -> Option<String> {
        let canonical = requested.to_ascii_lowercase();
        if self.accepted.iter().any(|v| *v == canonical) {
            *self.effort.lock().ok()? = Some(canonical.clone());
            Some(canonical)
        } else {
            None
        }
    }
}

struct ChatEffortRecorder {
    label: &'static str,
    fail: bool,
    seen: Mutex<Vec<Option<String>>>,
}

impl Club for ChatEffortRecorder {
    fn label(&self) -> &str {
        self.label
    }

    fn respond(&self, _p: &str) -> Result<String, String> {
        Ok("ok".to_string())
    }

    fn chat_with_effort(
        &self,
        _messages: &[ChatMsg],
        _tools: &[ToolDef],
        effort: Option<&str>,
    ) -> Result<ClubReply, String> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(effort.map(str::to_string));
        }
        if self.fail {
            Err("boom".to_string())
        } else {
            Ok(ClubReply::Text("ok".to_string()))
        }
    }
}

#[test]
fn fallback_chat_forwards_per_call_effort_to_the_answering_member() {
    let primary = Arc::new(ChatEffortRecorder {
        label: "primary",
        fail: true,
        seen: Mutex::new(Vec::new()),
    });
    let secondary = Arc::new(ChatEffortRecorder {
        label: "secondary",
        fail: false,
        seen: Mutex::new(Vec::new()),
    });
    let fc = FallbackClub::new(vec![
        Arc::clone(&primary) as Arc<dyn Club>,
        Arc::clone(&secondary) as Arc<dyn Club>,
    ]);
    let reply = fc.chat_with_effort(&[ChatMsg::user("hi")], &[], Some("high"));
    assert!(matches!(reply, Ok(ClubReply::Text(t)) if t == "ok"));
    assert_eq!(
        primary.seen.lock().unwrap().as_slice(),
        &[Some("high".to_string())]
    );
    assert_eq!(
        secondary.seen.lock().unwrap().as_slice(),
        &[Some("high".to_string())]
    );
}

#[test]
fn fallback_broadcasts_accepted_effort_to_every_chain_member() {
    let primary = Arc::new(EffortClub {
        label: "primary",
        accepted: &["low", "medium", "high"],
        effort: Mutex::new(None),
    });
    let secondary = Arc::new(EffortClub {
        label: "secondary",
        accepted: &["low", "medium", "high"],
        effort: Mutex::new(None),
    });
    let fc = FallbackClub::new(vec![
        Arc::clone(&primary) as Arc<dyn Club>,
        Arc::clone(&secondary) as Arc<dyn Club>,
    ]);
    assert_eq!(fc.set_reasoning_effort("high").as_deref(), Some("high"));
    assert_eq!(primary.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(secondary.reasoning_effort().as_deref(), Some("high"));
}

#[test]
fn fallback_rejected_effort_touches_no_member() {
    let primary = Arc::new(EffortClub {
        label: "primary",
        accepted: &["low", "medium", "high"],
        effort: Mutex::new(None),
    });
    let secondary = Arc::new(EffortClub {
        label: "secondary",
        accepted: &["low", "medium", "high"],
        effort: Mutex::new(None),
    });
    let fc = FallbackClub::new(vec![
        Arc::clone(&primary) as Arc<dyn Club>,
        Arc::clone(&secondary) as Arc<dyn Club>,
    ]);
    assert_eq!(fc.set_reasoning_effort("invented").as_deref(), None);
    assert_eq!(primary.reasoning_effort().as_deref(), None);
    assert_eq!(secondary.reasoning_effort().as_deref(), None);
}

#[test]
fn fallback_secondary_rejection_keeps_primary_canonical() {
    let primary = Arc::new(EffortClub {
        label: "primary",
        accepted: &["low", "medium", "high"],
        effort: Mutex::new(None),
    });
    let secondary = Arc::new(EffortClub {
        label: "secondary",
        accepted: &["low"],
        effort: Mutex::new(None),
    });
    let fc = FallbackClub::new(vec![
        Arc::clone(&primary) as Arc<dyn Club>,
        Arc::clone(&secondary) as Arc<dyn Club>,
    ]);
    assert_eq!(fc.set_reasoning_effort("high").as_deref(), Some("high"));
    assert_eq!(primary.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(secondary.reasoning_effort().as_deref(), None);
}

#[test]
fn retry_after_parses_delta_seconds_and_clamps() {
    let cap = Duration::from_secs(8);
    assert_eq!(retry_after(Some("5"), cap), Some(Duration::from_secs(5)));
    assert_eq!(retry_after(Some("  3 "), cap), Some(Duration::from_secs(3)));
    assert_eq!(retry_after(Some("999"), cap), Some(cap));
    assert_eq!(
        retry_after(Some("Wed, 21 Oct 2026 07:28:00 GMT"), cap),
        None
    );
    assert_eq!(retry_after(Some("soon"), cap), None);
    assert_eq!(retry_after(None, cap), None);
    assert_eq!(
        retry_after(Some("0.25"), cap),
        Some(Duration::from_millis(250))
    );
}

#[test]
fn retry_after_headers_and_anthropic_rate_limits_parse_subsecond() {
    let cap = Duration::from_secs(10);
    // retry-after-ms takes precedence over coarser retry-after seconds.
    let wait = super::retry::retry_after_from_headers(
        |k| match k {
            "retry-after-ms" => Some("175"),
            "retry-after" => Some("4"),
            _ => None,
        },
        cap,
    );
    assert_eq!(wait, Some(Duration::from_millis(175)));

    // Anthropic RFC 3339 reset + remaining requests headers are recognized.
    let mut ah = std::collections::HashMap::new();
    ah.insert(
        "anthropic-ratelimit-requests-remaining".to_string(),
        "2".to_string(),
    );
    ah.insert(
        "anthropic-ratelimit-requests-reset".to_string(),
        "2099-01-01T00:00:00Z".to_string(),
    );
    let parsed = parse_rate_limit_headers(|k| ah.get(k).cloned()).unwrap();
    assert_eq!(parsed.0, 2);
    assert!(parsed.1 > Duration::from_secs(60));

    // Token-bucket rate-limit headers are recognized even without request headers.
    let mut th = std::collections::HashMap::new();
    th.insert("x-ratelimit-remaining-tokens".to_string(), "0".to_string());
    th.insert("x-ratelimit-reset-tokens".to_string(), "250ms".to_string());
    assert_eq!(
        parse_rate_limit_headers(|k| th.get(k).cloned()),
        Some((0, Duration::from_millis(250)))
    );
}

#[test]
fn extract_api_error_handles_envelope_shapes() {
    let nested = serde_json::json!({ "error": { "message": "model is loading" } });
    assert_eq!(
        extract_api_error(&nested).as_deref(),
        Some("model is loading")
    );

    let stringy = serde_json::json!({ "error": "bad request" });
    assert_eq!(extract_api_error(&stringy).as_deref(), Some("bad request"));

    let coded = serde_json::json!({ "error": { "code": 500 } });
    assert!(extract_api_error(&coded).is_some());

    let ok = serde_json::json!({ "choices": [ { "message": { "content": "hi" } } ] });
    assert_eq!(extract_api_error(&ok), None);
}

#[test]
fn truncate_json_caps_long_bodies() {
    let small = serde_json::json!({ "a": 1 });
    assert_eq!(truncate_json(&small, 200), small.to_string());

    let big = serde_json::json!({ "junk": "x".repeat(500) });
    let out = truncate_json(&big, 64);
    assert!(out.ends_with('…'));
    assert_eq!(out.chars().count(), 65);
}

#[test]
fn sse_line_decoding() {
    match parse_sse_line("data: {\"choices\":[]}") {
        SseEvent::Chunk(v) => assert!(v["choices"].is_array()),
        _ => panic!("expected a chunk"),
    }
    assert!(matches!(parse_sse_line("data: [DONE]"), SseEvent::Done));
    assert!(matches!(parse_sse_line(": ping"), SseEvent::Ignore));
    assert!(matches!(parse_sse_line(""), SseEvent::Ignore));
    assert!(matches!(parse_sse_line("data: not json"), SseEvent::Ignore));
}

#[test]
fn stream_accumulates_text_deltas_and_forwards_them() {
    let mut acc = StreamAccumulator::default();
    let mut live = String::new();
    for piece in ["Hel", "lo", " world"] {
        let chunk = serde_json::json!({ "choices": [ { "delta": { "content": piece } } ] });
        if let Some(d) = acc.apply_chunk(&chunk).content {
            live.push_str(&d);
        }
    }
    assert_eq!(live, "Hello world");
    match acc.into_reply(true) {
        ClubReply::Text(t) => assert_eq!(t, "Hello world"),
        _ => panic!("expected text"),
    }
}

#[test]
fn stream_separates_reasoning_from_content() {
    let mut acc = StreamAccumulator::default();
    let d1 = acc.apply_chunk(
        &serde_json::json!({ "choices": [ { "delta": { "reasoning_content": "let me think" } } ] }),
    );
    assert_eq!(d1.reasoning.as_deref(), Some("let me think"));
    assert!(d1.content.is_none());
    let d2 =
        acc.apply_chunk(&serde_json::json!({ "choices": [ { "delta": { "content": "42" } } ] }));
    assert_eq!(d2.content.as_deref(), Some("42"));
    assert!(d2.reasoning.is_none());
    match acc.into_reply(true) {
        ClubReply::Text(t) => assert_eq!(t, "42", "reasoning must not pollute the answer"),
        _ => panic!("expected text"),
    }
}

#[test]
fn stream_assembles_tool_call_across_chunks() {
    let mut acc = StreamAccumulator::default();
    let chunks = [
        serde_json::json!({ "choices": [ { "delta": { "tool_calls": [
                { "index": 0, "id": "call_1", "function": { "name": "shell", "arguments": "" } } ] } } ] }),
        serde_json::json!({ "choices": [ { "delta": { "tool_calls": [
                { "index": 0, "function": { "arguments": "{\"cmd\":\"" } } ] } } ] }),
        serde_json::json!({ "choices": [ { "delta": { "tool_calls": [
                { "index": 0, "function": { "arguments": "ls\"}" } } ] } } ] }),
        serde_json::json!({ "choices": [ { "delta": {}, "finish_reason": "tool_calls" } ] }),
    ];
    for c in &chunks {
        acc.apply_chunk(c);
    }
    assert_eq!(acc.finish_reason.as_deref(), Some("tool_calls"));
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "call_1");
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args["cmd"], "ls");
        }
        _ => panic!("expected tool calls"),
    }
}

fn apply_arg_chunk(
    acc: &mut StreamAccumulator,
    index: u64,
    id: Option<&str>,
    name: Option<&str>,
    arguments: serde_json::Value,
) -> ChunkDelta {
    let mut call = serde_json::json!({ "index": index, "function": { "arguments": arguments } });
    if let Some(id) = id {
        call["id"] = serde_json::json!(id);
    }
    if let Some(name) = name {
        call["function"]["name"] = serde_json::json!(name);
    }
    acc.apply_chunk(&serde_json::json!({ "choices": [{ "delta": { "tool_calls": [call] } }] }))
}

#[test]
fn carbon_stream_folds_cumulative_argument_snapshots() {
    let mut acc = StreamAccumulator::default().with_cumulative_tool_args();
    let snapshots = [
        r#"{"path":"#,
        r##"{"path":"MORNING.md""##,
        r#"{"path":"MORNING.md"}"#,
    ];
    for (i, args) in snapshots.iter().enumerate() {
        let activity = apply_arg_chunk(
            &mut acc,
            0,
            (i == 0).then_some("call_1"),
            (i == 0).then_some("read_file"),
            serde_json::json!(args),
        );
        assert!(activity.model_activity, "a grown snapshot is new arguments");
    }
    let repeat = apply_arg_chunk(&mut acc, 0, None, None, serde_json::json!(snapshots[2]));
    assert!(!repeat.model_activity);
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "call_1");
            assert_eq!(calls[0].name, "read_file");
            assert_eq!(calls[0].args["path"], "MORNING.md");
            assert!(calls[0].args.get("__angel_unrecoverable_tool_args").is_none());
        }
        other => panic!("expected the folded read, got {other:?}"),
    }
}

#[test]
fn carbon_stream_collapses_repeated_empty_object_snapshots() {
    let mut acc = StreamAccumulator::default().with_cumulative_tool_args();
    for _ in 0..2 {
        apply_arg_chunk(
            &mut acc,
            0,
            Some("call_1"),
            Some("shell"),
            serde_json::json!("{}"),
        );
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => assert_eq!(calls[0].args, serde_json::json!({})),
        other => panic!("expected one empty object, got {other:?}"),
    }
}

#[test]
fn carbon_stream_replaces_a_grown_object_snapshot_that_is_not_a_prefix() {
    let mut acc = StreamAccumulator::default().with_cumulative_tool_args();
    apply_arg_chunk(
        &mut acc,
        0,
        Some("call_1"),
        Some("read_file"),
        serde_json::json!({"path": "MORNING.md"}),
    );
    apply_arg_chunk(
        &mut acc,
        0,
        None,
        None,
        serde_json::json!({"path": "MORNING.md", "offset": 1}),
    );
    apply_arg_chunk(&mut acc, 0, None, None, serde_json::json!({}));
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls[0].args["path"], "MORNING.md");
            assert_eq!(calls[0].args["offset"], 1);
        }
        other => panic!("expected the grown object, got {other:?}"),
    }
}

#[test]
fn carbon_stream_folds_each_call_index_on_its_own() {
    let mut acc = StreamAccumulator::default().with_cumulative_tool_args();
    apply_arg_chunk(&mut acc, 0, Some("a"), Some("read_file"), serde_json::json!(r#"{"path":"#));
    apply_arg_chunk(&mut acc, 1, Some("b"), Some("shell"), serde_json::json!("{}"));
    apply_arg_chunk(&mut acc, 0, None, None, serde_json::json!(r#"{"path":"MORNING.md"}"#));
    apply_arg_chunk(&mut acc, 1, None, None, serde_json::json!("{}"));
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0].args["path"], "MORNING.md");
            assert_eq!(calls[1].args, serde_json::json!({}));
        }
        other => panic!("expected two independent calls, got {other:?}"),
    }
}

#[test]
fn delta_stream_concatenates_argument_snapshots_and_prefix_fragments() {
    let mut acc = StreamAccumulator::default();
    let snapshots = [
        r#"{"path":"#,
        r##"{"path":"MORNING.md""##,
        r#"{"path":"MORNING.md"}"#,
    ];
    assert_eq!(snapshots.iter().map(|s| s.len()).sum::<usize>(), 49);
    for (i, args) in snapshots.into_iter().enumerate() {
        apply_arg_chunk(
            &mut acc,
            0,
            (i == 0).then_some("call_1"),
            (i == 0).then_some("read_file"),
            serde_json::json!(args),
        );
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            let invalid = &calls[0].args["__angel_unrecoverable_tool_args"];
            assert_eq!(invalid["length"], 49);
            assert_eq!(invalid["digest"], "fnv64:1fb5086e69e63312");
        }
        other => panic!("expected the concatenated failure, got {other:?}"),
    }

    let mut acc = StreamAccumulator::default();
    for args in ["{}", "{}"] {
        apply_arg_chunk(&mut acc, 0, Some("call_1"), Some("shell"), serde_json::json!(args));
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(
                calls[0].args["__angel_unrecoverable_tool_args"]["digest"],
                "fnv64:5d52c65b1031a925"
            );
        }
        other => panic!("expected {{}}, got {other:?}"),
    }

    let mut acc = StreamAccumulator::default();
    for args in [r##"{"echo":""##, r##"{"echo":"hi"}"##] {
        apply_arg_chunk(&mut acc, 0, Some("call_1"), Some("shell"), serde_json::json!(args));
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert!(
                calls[0].args.get("__angel_unrecoverable_tool_args").is_some(),
                "a delta that repeats the prefix must stay concatenated, got {}",
                calls[0].args
            );
        }
        other => panic!("expected concatenated deltas, got {other:?}"),
    }
}

#[test]
fn stream_prefers_tool_calls_over_preamble_text() {
    let mut acc = StreamAccumulator::default();
    acc.apply_chunk(
        &serde_json::json!({ "choices": [ { "delta": { "content": "let me check" } } ] }),
    );
    acc.apply_chunk(
        &serde_json::json!({ "choices": [ { "delta": { "tool_calls": [
            { "index": 0, "id": "c", "function": { "name": "grep", "arguments": "{}" } } ] } } ] }),
    );
    assert!(matches!(acc.into_reply(true), ClubReply::Calls(_)));
}

#[test]
fn extracts_xml_function_tool_envelope() {
    let raw = r#"
            </function>
            </tool_call>
            <tool_call>
            <function= delegate extra>{"club":"coder","task":"Inspect repo. Do not edit."}</function>
            </tool_call>
            <tool_call>
            <function=shell>{"cmd":"pwd && ls","timeout":10000}</function>
            </tool_call>
        "#;
    let calls = extract_prose_tool_calls(raw);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].id, "prose_0");
    assert_eq!(calls[0].name, "delegate");
    assert_eq!(calls[0].args["club"], "coder");
    assert_eq!(calls[0].args["task"], "Inspect repo. Do not edit.");
    assert_eq!(calls[1].name, "shell");
    assert_eq!(calls[1].args["cmd"], "pwd && ls");
}

#[test]
fn stream_recovers_xml_function_tool_envelope() {
    let mut acc = StreamAccumulator::default();
    for piece in [
        "<tool_call><function= shell>",
        "{\"cmd\":\"pwd; ls src\"}",
        "</function></tool_call>",
    ] {
        acc.apply_chunk(&serde_json::json!({ "choices": [ { "delta": { "content": piece } } ] }));
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "prose_0");
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args["cmd"], "pwd; ls src");
        }
        _ => panic!("expected recovered prose tool call"),
    }
}

#[test]
fn stream_keeps_wrapper_looking_text_when_no_tools_offered() {
    let mut acc = StreamAccumulator::default();
    acc.apply_chunk(&serde_json::json!({ "choices": [ { "delta": { "content":
            "The parser looks for <tool_call><function=shell>{\"cmd\":\"ls\"}</function></tool_call> wrappers." } } ] }));
    match acc.into_reply(false) {
        ClubReply::Text(t) => assert!(t.contains("<tool_call>")),
        ClubReply::Calls(_) => panic!("tool-less request must never yield recovered calls"),
    }
}

#[test]
fn raw_tool_markup_detector_flags_unexecuted_wrappers_only() {
    assert!(contains_raw_tool_markup(
        r#"<tool_call name="shell">{"command":"ls"}</tool_call>"#
    ));
    assert!(contains_raw_tool_markup(
        r#"ok <function=shell>{"cmd":"ls"}</function>"#
    ));
    assert!(contains_raw_tool_markup("[TOOL_CALLS][]"));
    assert!(contains_raw_tool_markup(
        r#"<longcat_tool_call>shell
<longcat_arg_key>command</longcat_arg_key>
<longcat_arg_value>find /workspace/fixture-overworld -maxdepth 4 -type f</longcat_arg_value>
</longcat_tool_call>"#
    ));
    assert!(contains_raw_tool_markup(
        r#"angel <longcat_tool_call>shell
<parameter=command>cd /workspace/fixture-overworld && ls -la</parameter>
</function>"#
    ));
    assert!(contains_raw_tool_markup(
        r#"<PARAMETER=command>cd /tmp && pwd</parameter>"#
    ));
    assert!(contains_raw_tool_markup(r#"<SHELL>{cmd: pwd}"#));
    assert!(!contains_raw_tool_markup(
        "never print `<tool_call>` markup as chat text"
    ));
    assert!(!contains_raw_tool_markup(
        "```rust\nrest.find(\"<tool_call\");\n<SHELL>{\"cmd\":\"x\"}\n```"
    ));
    assert!(!contains_raw_tool_markup("use Vec<STRING> where a < b"));
    assert!(!contains_raw_tool_markup("replace <TOKEN> with your key"));
    assert!(!contains_raw_tool_markup("Status report:\n- Workspace: ok"));
}

#[test]
fn stream_recovers_named_attr_tool_call_envelope() {
    let mut acc = StreamAccumulator::default();
    for piece in [
        "I'll inspect the workspace.\n<tool_call name=\"shell\">\n",
        "{\"command\": \"pwd && ls -lah\", \"with_approval\": false}\n",
        "</tool_call>",
    ] {
        acc.apply_chunk(&serde_json::json!({ "choices": [ { "delta": { "content": piece } } ] }));
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "prose_0");
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args["command"], "pwd && ls -lah");
        }
        _ => panic!("expected recovered named-attribute tool call"),
    }
}

#[test]
fn stream_recovers_xml_name_args_tool_envelope() {
    let mut acc = StreamAccumulator::default();
    for piece in [
        "<tool_call>\n<name>shell</name>\n",
        "<args>{\"cmd\":\"cat README.md\"}</args>\n",
        "</tool_call>",
    ] {
        acc.apply_chunk(&serde_json::json!({ "choices": [ { "delta": { "content": piece } } ] }));
    }
    match acc.into_reply(true) {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "prose_0");
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args["cmd"], "cat README.md");
        }
        _ => panic!("expected recovered XML name/args tool call"),
    }
}

#[test]
fn extracts_bare_invocation_sequence_only_when_all_tool_syntax() {
    let raw = r#"delegate("coder", "Inspect repo")self_map({"module":"swarm"})"#;
    let calls = extract_prose_tool_calls(raw);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "delegate");
    assert_eq!(calls[0].args["club"], "coder");
    assert_eq!(calls[0].args["task"], "Inspect repo");
    assert_eq!(calls[1].name, "self_map");
    assert_eq!(calls[1].args["module"], "swarm");

    let prose = r#"I might call delegate("coder", "Inspect repo") later."#;
    assert!(
        extract_prose_tool_calls(prose).is_empty(),
        "bare invocations embedded in prose must stay prose"
    );
}

#[test]
fn stream_absorbs_non_streaming_message_shape() {
    let mut acc = StreamAccumulator::default();
    let full = serde_json::json!({
        "choices": [ { "message": { "content": "complete answer" }, "finish_reason": "stop" } ]
    });
    assert_eq!(
        acc.apply_chunk(&full).content.as_deref(),
        Some("complete answer")
    );
    match acc.into_reply(true) {
        ClubReply::Text(t) => assert_eq!(t, "complete answer"),
        _ => panic!("expected text"),
    }
}

#[test]
fn http_club_streams_text_over_a_real_socket() {
    use std::io::Write;
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _request = read_http_request(&mut sock);
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
            ": keep-alive comment line\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\", world\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        sock.write_all(resp.as_bytes())
            .expect("write canned SSE response");
    });

    let club = HttpClub::new("test", format!("http://{addr}"), "m", None);
    let mut deltas = Vec::new();
    let cancel = AtomicBool::new(false);
    let reply = club.chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |d| {
        if let StreamDelta::Content(t) = d {
            deltas.push(t.to_string())
        }
    });
    server.join().unwrap();
    let reply = reply.unwrap();

    assert_eq!(deltas, vec!["Hello".to_string(), ", world".to_string()]);
    match reply {
        ClubReply::Text(t) => assert_eq!(t, "Hello, world"),
        other => panic!("expected text reply, got {other:?}"),
    }
}

fn cumulative_argument_sse() -> String {
    let snapshots = [
        r#"{"path":"#,
        r##"{"path":"MORNING.md""##,
        r#"{"path":"MORNING.md"}"#,
    ];
    let mut body = String::new();
    for (i, args) in snapshots.iter().enumerate() {
        let mut call = serde_json::json!({
            "index": 0,
            "function": { "arguments": args }
        });
        if i == 0 {
            call["id"] = serde_json::json!("call_1");
            call["type"] = serde_json::json!("function");
            call["function"]["name"] = serde_json::json!("read_file");
        }
        let chunk = serde_json::json!({ "choices": [{ "delta": { "tool_calls": [call] } }] });
        body.push_str("data: ");
        body.push_str(&chunk.to_string());
        body.push_str("\n\n");
    }
    body.push_str("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n");
    body.push_str("data: [DONE]\n\n");
    body
}

fn serve_sse(body: String) -> (String, std::thread::JoinHandle<()>) {
    use std::io::Write;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _request = read_http_request(&mut sock);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        sock.write_all(resp.as_bytes()).unwrap();
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn carbon_http_stream_folds_cumulative_tool_arguments() {
    let (base, server) = serve_sse(cumulative_argument_sse());
    let club = HttpClub::new("carbon", base, "gemini-4-carbon", None).with_gemini_thought_signatures();
    let reply = club
        .chat_streaming(&[ChatMsg::user("read the note")], &[], &AtomicBool::new(false), &mut |_| {})
        .expect("carbon stream completes");
    server.join().unwrap();
    match reply {
        ClubReply::Calls(calls) => {
            assert_eq!(calls[0].name, "read_file");
            assert_eq!(calls[0].args["path"], "MORNING.md");
        }
        other => panic!("expected a folded tool call, got {other:?}"),
    }

    let (base, server) = serve_sse(cumulative_argument_sse());
    let club = HttpClub::new("generic", base, "m", None);
    let reply = club
        .chat_streaming(&[ChatMsg::user("read the note")], &[], &AtomicBool::new(false), &mut |_| {})
        .expect("generic stream completes");
    server.join().unwrap();
    match reply {
        ClubReply::Calls(calls) => {
            let invalid = &calls[0].args["__angel_unrecoverable_tool_args"];
            assert_eq!(invalid["length"], 49);
            assert_eq!(invalid["digest"], "fnv64:1fb5086e69e63312");
        }
        other => panic!("expected concatenated arguments, got {other:?}"),
    }
}

#[test]
fn http_club_marks_prose_when_stream_eof_arrives_without_a_terminal_event() {
    let _guard = env_lock();
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf);
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"partial answer\"}}]}\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        let _ = sock.write_all(response.as_bytes());
    });

    let club = HttpClub::new("test", format!("http://{addr}"), "m", None);
    let mut deltas = Vec::new();
    let reply = club
        .chat_streaming(
            &[ChatMsg::user("hi")],
            &[],
            &AtomicBool::new(false),
            &mut |delta| {
                if let StreamDelta::Content(text) = delta {
                    deltas.push(text.to_string());
                }
            },
        )
        .expect_err("partial prose is a transport failure");
    server.join().unwrap();

    assert_eq!(deltas.first().map(String::as_str), Some("partial answer"));
    assert!(
        deltas
            .last()
            .is_some_and(|text| text.contains("provider stream ended before completion")),
        "the live transcript must expose the disconnect: {deltas:?}"
    );
    assert!(reply.starts_with(INCOMPLETE_STREAM_ERR));
    assert!(reply.contains("partial answer"));
}

#[test]
fn http_club_stream_usage_replaces_repeated_frames_within_one_attempt() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf);
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1}}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"prompt_tokens_details\":{\"cached_tokens\":2}}}\n\n",
            "data: [DONE]\n\n",
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        let _ = sock.write_all(response.as_bytes());
    });

    let club = HttpClub::new("test", format!("http://{addr}"), "m", None);
    let reply = club
        .chat_streaming(
            &[ChatMsg::user("hi")],
            &[],
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .expect("stream completes");
    server.join().unwrap();
    assert!(matches!(reply, ClubReply::Text(ref text) if text == "ok"));
    assert_eq!(
        club.token_usage(),
        Some(TokenUsage {
            turns: 1,
            last_input: 3,
            last_output: 2,
            last_reasoning: 0,
            total_input: 3,
            total_output: 2,
            total_reasoning: 0,
        })
    );
    assert_eq!(
        club.cache_usage(),
        CacheUsage {
            read_input_tokens: 2,
            read_accounting_responses: 1,
            ..CacheUsage::default()
        }
    );
}

#[test]
fn interrupted_stream_marker_is_visible_and_normalizes_trailing_space() {
    assert_eq!(
        mark_stream_interrupted("useful partial  \n"),
        "useful partial\n\n[response interrupted: provider stream ended before completion]"
    );
}

#[test]
fn http_club_rejects_stream_cutoff_finish_reason_length() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_TEST_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf);
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            "data: [DONE]\n\n",
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    let club = HttpClub::new("test", format!("http://{addr}"), "m", None);
    let cancel = AtomicBool::new(false);
    let err = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |_| {})
        .expect_err("length finish must fail closed");
    server.join().unwrap();

    assert!(
        err.contains("provider/model reached its native output limit"),
        "{err}"
    );
}

fn serve_once(response: String) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = sock.read(&mut buf);
        let _ = sock.write_all(response.as_bytes());
        let _ = sock.flush();
        let _ = sock.read(&mut buf);
    });
    (format!("http://{addr}"), handle)
}

fn json_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
        body.len()
    )
}

fn http_response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn buffered_sota_link_keeps_truncated_prose() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_DEEPSEEK_V4_PRO_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let resp = json_response(
        r#"{"choices":[{"message":{"content":"a partial but usable draft"},"finish_reason":"length"}]}"#,
    );
    let (base, handle) = serve_once(resp);
    let club = HttpClub::new("deepseek-v4-pro", base, "m", None).sota_tuned();
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("a SOTA link keeps a truncated prose draft");
    handle.join().unwrap();
    match reply {
        ClubReply::Text(t) => {
            assert!(t.contains("a partial but usable draft"), "{t}");
            assert!(
                t.contains("provider/model reached its native output limit"),
                "{t}"
            );
        }
        ClubReply::Calls(_) => panic!("expected kept prose, not tool calls"),
    }
    assert_eq!(club.truncation_usage().episodes, 1);
    assert_eq!(club.truncation_usage().retained_partials, 1);
}

#[test]
fn buffered_untuned_club_rejects_truncated_prose() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_TEST_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let resp = json_response(
        r#"{"choices":[{"message":{"content":"a partial draft"},"finish_reason":"length"}]}"#,
    );
    let (base, handle) = serve_once(resp);
    let club = HttpClub::new("test", base, "m", None);
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("untuned clubs fail closed on truncation");
    handle.join().unwrap();
    assert!(
        err.contains("provider/model reached its native output limit"),
        "{err}"
    );
}

#[test]
fn truncated_tool_call_fails_closed_even_on_sota_link() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_DEEPSEEK_V4_PRO_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let resp = json_response(
        r#"{"choices":[{"message":{"tool_calls":[{"id":"c1","function":{"name":"shell","arguments":"{\"cmd\":\"l"}}]},"finish_reason":"length"}]}"#,
    );
    let (base, handle) = serve_once(resp);
    let club = HttpClub::new("deepseek-v4-pro", base, "m", None).sota_tuned();
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("a truncated tool call is unsafe to keep");
    handle.join().unwrap();
    assert!(
        err.contains("provider/model reached its native output limit"),
        "{err}"
    );
}

#[test]
fn stream_sota_link_keeps_truncated_prose() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_DEEPSEEK_V4_PRO_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let resp = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"streamed partial\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n",
    )
    .to_string();
    let (base, handle) = serve_once(resp);
    let club = HttpClub::new("deepseek-v4-pro", base, "m", None).sota_tuned();
    let cancel = AtomicBool::new(false);
    let reply = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |_| {})
        .expect("a SOTA link keeps a truncated stream");
    handle.join().unwrap();
    match reply {
        ClubReply::Text(t) => {
            assert!(t.contains("streamed partial"), "{t}");
            assert!(
                t.contains("provider/model reached its native output limit"),
                "{t}"
            );
        }
        ClubReply::Calls(_) => panic!("expected kept prose, not tool calls"),
    }
    assert_eq!(club.truncation_usage().episodes, 1);
    assert_eq!(club.truncation_usage().retained_partials, 1);
}

#[test]
fn sota_link_omits_product_side_max_tokens_default() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _tuned = ScopedEnv::unset("ANGEL_MOA_DEFAULTS_PROBE_MAX_TOKENS");
    let _plain = ScopedEnv::unset("ANGEL_MOA_PLAIN_PROBE_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let tuned =
        HttpClub::new("moa-defaults-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = tuned
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build tuned body");
    assert!(
        body.get("max_tokens").is_none(),
        "SOTA requests must leave output length provider-native: {body}"
    );
    assert_eq!(
        tuned.route_metadata().output_budget,
        OutputBudgetPolicy::ProviderNative
    );

    let plain = HttpClub::new("moa-plain-probe", "http://127.0.0.1:9/v1", "m", None);
    let body = plain
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build plain body");
    assert!(
        body.get("max_tokens").is_none(),
        "local fleet body must stay byte-identical: {body}"
    );
    assert_eq!(
        plain.route_metadata().output_budget,
        OutputBudgetPolicy::ProviderNative
    );
}

#[test]
fn max_tokens_env_override_beats_sota_default() {
    let key = "ANGEL_MOA_OVERRIDE_PROBE_MAX_TOKENS";
    let _guard = env_lock();
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "4096");
    let _per_club = ScopedEnv::set(key, "512");
    resync_max_tokens_env_from_env();
    let tuned =
        HttpClub::new("moa-override-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = tuned.build_body(&[ChatMsg::user("hi")], &[], false);
    assert_eq!(
        body.expect("build body")["max_tokens"],
        serde_json::json!(512)
    );
    let metadata = tuned.route_metadata();
    assert_eq!(
        metadata.output_budget,
        OutputBudgetPolicy::Explicit {
            tokens: 512,
            source: OutputBudgetSource::PerClubEnv,
        }
    );
    assert_eq!(
        metadata.output_budget_provenance.as_deref(),
        Some("ANGEL_MOA_OVERRIDE_PROBE_MAX_TOKENS")
    );
}

#[test]
fn glm_official_route_sends_model_card_output_budget() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_PROBE_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    for (base, model) in [
        ("https://api.z.ai/api/coding/paas/v4", "glm-5.3"),
        ("https://api.z.ai/api/coding/paas/v4", "glm-5.4"),
        ("https://api.z.ai/api/paas/v4", "glm-5.3-flash"),
        ("https://open.bigmodel.cn/api/paas/v4", "GLM-5.3"),
        ("https://open.bigmodel.cn/api/paas/v4", "GLM-5.4"),
    ] {
        let club = HttpClub::new("glm-probe", base, model, None).sota_tuned();
        let body = club
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .expect("GLM body");
        assert_eq!(
            body["max_tokens"],
            serde_json::json!(131_072),
            "{base} {model}"
        );
        assert_eq!(
            club.route_metadata().output_budget,
            OutputBudgetPolicy::Explicit {
                tokens: 131_072,
                source: OutputBudgetSource::ModelCard,
            },
            "{base} {model}"
        );
    }
    let local = HttpClub::new("glm-probe", "http://127.0.0.1:9/v1", "glm-5.3", None).sota_tuned();
    let body = local
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("local GLM body");
    assert!(body.get("max_tokens").is_none(), "self-hosted GLM: {body}");
    let spoof = HttpClub::new("glm-probe", "https://api.z.ai.example/v1", "glm-5.3", None);
    let body = spoof
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("lookalike host body");
    assert!(body.get("max_tokens").is_none(), "lookalike host: {body}");

    let _pin = ScopedEnv::set("ANGEL_GLM_PROBE_MAX_TOKENS", "4096");
    resync_max_tokens_env_from_env();
    let pinned = HttpClub::new(
        "glm-probe",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3",
        None,
    );
    let body = pinned
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("pinned GLM body");
    assert_eq!(body["max_tokens"], serde_json::json!(4096));
}

#[test]
fn longcat_uses_its_exact_output_budget_prefix() {
    let _guard = env_lock();
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "4096");
    let _longcat = ScopedEnv::set("ANGEL_LONGCAT_MAX_TOKENS", "512");
    resync_max_tokens_env_from_env();
    let club = HttpClub::new("longcat", "http://127.0.0.1:9/v1", "m", None);
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build LongCat body");
    assert_eq!(body["max_tokens"], serde_json::json!(512));
    assert_eq!(
        club.route_metadata()
            .output_budget
            .label(club.route_metadata().output_budget_provenance.as_deref()),
        "output: 512 · ANGEL_LONGCAT_MAX_TOKENS"
    );
}

#[test]
fn explicit_512_truncation_names_the_configured_request_cap() {
    let _guard = env_lock();
    let _cap = ScopedEnv::set("ANGEL_CAP_MARKER_PROBE_MAX_TOKENS", "512");
    resync_max_tokens_env_from_env();
    let response = json_response(
        r#"{"choices":[{"message":{"content":"retained partial"},"finish_reason":"length"}]}"#,
    );
    let (base, handle) = serve_once(response);
    let club = HttpClub::new("cap-marker-probe", base, "m", None).sota_tuned();
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("usable capped prose is retained");
    handle.join().unwrap();
    assert!(matches!(
        reply,
        ClubReply::Text(text)
            if text.contains("response incomplete: configured request cap was 512 tokens")
    ));
}

#[test]
fn openrouter_provider_prefix_can_disable_reasoning_for_model_id_labels() {
    let _guard = env_lock();
    let key = "ANGEL_OPENROUTER_REASONING_EFFORT";
    let previous = std::env::var_os(key);
    unsafe { std::env::set_var(key, "none") };
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "tencent/hy3:free",
        "https://openrouter.ai/api/v1",
        "tencent/hy3:free",
        Some("test-key".to_string()),
    )
    .sota_tuned();
    let body = club
        .build_body(&[ChatMsg::user("verify this")], &[], false)
        .expect("build OpenRouter body");
    match previous {
        Some(value) => unsafe { std::env::set_var(key, value) },
        None => unsafe { std::env::remove_var(key) },
    }
    resync_reasoning_effort_env_from_env();
    assert_eq!(body["reasoning_effort"], serde_json::json!("none"));
}

#[test]
fn http_set_reasoning_effort_canonicalizes_and_reports() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::unset("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    assert_eq!(club.set_reasoning_effort("HIGH").as_deref(), Some("high"));
    assert_eq!(club.reasoning_effort().as_deref(), Some("high"));
}

#[test]
fn http_set_reasoning_effort_rejects_unknown_value() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::unset("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    assert_eq!(
        club.set_reasoning_effort("medium").as_deref(),
        Some("medium")
    );
    assert!(club.set_reasoning_effort("invented").is_none());
    assert_eq!(club.reasoning_effort().as_deref(), Some("medium"));
}

#[test]
fn http_override_beats_env_in_build_body() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::set("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT", "low");
    let _global = ScopedEnv::set("ANGEL_REASONING_EFFORT", "low");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    assert_eq!(club.set_reasoning_effort("high").as_deref(), Some("high"));
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
}

#[test]
fn http_per_call_effort_beats_stored_override_and_env() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::set("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT", "low");
    let _global = ScopedEnv::set("ANGEL_REASONING_EFFORT", "low");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    assert_eq!(
        club.set_reasoning_effort("medium").as_deref(),
        Some("medium")
    );
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
    assert_eq!(club.reasoning_effort().as_deref(), Some("medium"));
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("medium"));
}

#[test]
fn http_env_only_build_body_is_unchanged() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::set("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT", "medium");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("medium"));
}

#[test]
fn http_non_reasoning_metadata_suppresses_effort() {
    let _guard = env_lock();
    let _per_club = ScopedEnv::set("ANGEL_DEEPSEEK_V4_PRO_REASONING_EFFORT", "high");
    let _global = ScopedEnv::set("ANGEL_REASONING_EFFORT", "high");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("deepseek-v4-pro", "http://127.0.0.1:9/v1", "m", None);
    club.inject_metadata_for_tests(Metadata {
        supports_reasoning: Some(false),
        ..Default::default()
    });
    assert!(club.reasoning_levels().is_empty());
    assert!(club.set_reasoning_effort("high").is_none());
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert!(body.get("reasoning_effort").is_none());
    let gate = club.effort_gate_usage();
    assert_eq!(gate.withheld, 1);
    let last = gate.last.expect("a withheld effort records its reason");
    assert!(
        last.contains("withheld") && last.contains("catalog"),
        "{last}"
    );
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("low"))
        .expect("build body");
    assert!(body.get("reasoning_effort").is_none());
    assert_eq!(club.effort_gate_usage().withheld, 2);
    let _ = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(club.effort_gate_usage().withheld, 3, "seat→env flip is new");
    let _ = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(club.effort_gate_usage().withheld, 3);
}

#[test]
fn folklore_names_promote_but_never_declare_no() {
    assert_eq!(folklore_reasoning("deepseek-r1-distill-32b"), Some(true));
    assert_eq!(folklore_reasoning("o3-mini"), Some(true));
    assert_eq!(folklore_reasoning("tencent/hy3:free"), None);
    assert_eq!(folklore_reasoning("gemma-4-27b-it"), None);
}

fn local_gateway_bag() -> Bag {
    let catalog = Arc::new(crate::agent::codex_catalog::CatalogLoad::load(
        None,
        Vec::new,
    ));
    Bag::standard_in_run(Arc::new(crate::agent::codex_startup::CodexStartup {
        selection: codex_selection::Selection {
            model: String::new(),
            effort: String::new(),
            model_source: "fallback",
            effort_source: "fallback",
            error: None,
        },
        catalog,
        shared: None,
    }))
}

#[test]
fn local_gateway_modes_share_one_probe_and_select_the_model_on_the_wire() {
    use crate::ui::agent_panel::controls::AgentMenuKind;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let _guard = env_lock();
    let mut app = crate::seed_preview_app();
    let catalog = r#"{"data":[
      {"id":"other/default","max_model_len":1024},
      {"id":"vendor/a","max_model_len":8192,"supported_reasoning_levels":["low"]},
      {"id":"vendor/b","max_model_len":32768,"supported_reasoning_levels":[{"effort":"high"}]}
    ]}"#;
    let reply =
        r#"{"choices":[{"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#;
    let (url, requests, server) = serve_seq(vec![json_response(catalog), json_response(reply)]);
    let _url = ScopedEnv::set("ANGEL_LOCAL_URL", &format!("{url}/v1"));
    let _models = ScopedEnv::set("ANGEL_LOCAL_MODELS", " vendor/b, vendor/a, ,vendor/b ");
    let _pin = ScopedEnv::set("ANGEL_LOCAL_MODEL", "other/default");
    let _extra = ScopedEnv::unset("ANGEL_LOCAL_URLS");
    let _driver = ScopedEnv::set("ANGEL_DRIVER", "local");
    let _sweep = ScopedEnv::set("ANGEL_BAG_PROBE", "0");
    let _scan = ScopedEnv::set("ANGEL_SCAN", "0");
    let _probe = ScopedEnv::set("ANGEL_PROBE", "0");
    app.bag = local_gateway_bag();

    let choices = app.bag.route_choices();
    let ids: Vec<_> = choices
        .iter()
        .filter(|c| c.agent == "local" && c.driver == "local")
        .map(|c| c.model.as_str())
        .collect();
    assert_eq!(ids, ["vendor/b", "vendor/a"]);
    assert_eq!(app.bag.in_hand().metadata().unwrap().context_window, 32768);
    assert_eq!(app.bag.reasoning_levels(), &["high"]);
    app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(
        app.bag.in_hand().model_identity().as_deref(),
        Some("vendor/a")
    );
    app.input = "draft".into();
    app.cursor = 5;
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(app.cursor, 4, "an arrow still edits a draft");
    app.input.clear();
    app.cursor = 0;
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(
        app.bag.in_hand().model_identity().as_deref(),
        Some("vendor/b")
    );

    app.input = "/model vendor/a".into();
    app.cursor = app.input.chars().count();
    app.submit();
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        app.bag.in_hand().model_identity().as_deref(),
        Some("vendor/a")
    );
    app.input = "/think".into();
    app.cursor = app.input.chars().count();
    app.submit();
    assert_eq!(app.agent_menu.unwrap().kind, AgentMenuKind::Thinking);
    assert_eq!(app.bag.reasoning_levels(), &["low"]);
    let selected = app.bag.in_hand();
    assert_eq!(selected.metadata().unwrap().context_window, 8192);
    assert!(selected.set_reasoning_effort("high").is_none());
    assert_eq!(selected.set_reasoning_effort("LOW").as_deref(), Some("low"));
    selected.chat(&[ChatMsg::user("hello")], &[]).unwrap();

    server.join().unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].starts_with("GET /v1/models "));
    assert!(requests[1].starts_with("POST /v1/chat/completions "));
    let body: serde_json::Value =
        serde_json::from_str(requests[1].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(body["model"], "vendor/a");
    assert_eq!(body["reasoning_effort"], "low");
}

#[test]
fn local_gateway_unset_keeps_both_legacy_identity_paths() {
    let _guard = env_lock();
    let _list = ScopedEnv::unset("ANGEL_LOCAL_MODELS");
    let _extra = ScopedEnv::unset("ANGEL_LOCAL_URLS");
    let _driver = ScopedEnv::set("ANGEL_DRIVER", "local");
    let _sweep = ScopedEnv::set("ANGEL_BAG_PROBE", "0");
    let _scan = ScopedEnv::set("ANGEL_SCAN", "0");
    let _probe = ScopedEnv::set("ANGEL_PROBE", "0");
    for (pin, expected) in [(None, "first"), (Some("second"), "second")] {
        let (url, requests, server) = serve_seq(vec![json_response(
            r#"{"data":[{"id":"first"},{"id":"second"}]}"#,
        )]);
        let _url = ScopedEnv::set("ANGEL_LOCAL_URL", &format!("{url}/v1"));
        let _pin = match pin {
            Some(model) => ScopedEnv::set("ANGEL_LOCAL_MODEL", model),
            None => ScopedEnv::unset("ANGEL_LOCAL_MODEL"),
        };
        let bag = local_gateway_bag();
        assert_eq!(bag.in_hand().model_identity().as_deref(), Some(expected));
        assert_eq!(bag.agents[0].slots.len(), 2, "one direct mode plus swarm");
        server.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
    }
}

#[test]
fn catalog_capabilities_reads_by_id_declarations() {
    let catalog = serde_json::json!({
        "data": [
            { "id": "a/chat", "context_length": 32_768,
              "supported_parameters": ["temperature", "top_p"] },
            { "id": "b/reasoner", "context_length": 131_072,
              "supported_parameters": ["temperature", "reasoning", "include_reasoning"] },
        ]
    });
    assert_eq!(
        catalog_capabilities(&catalog, "b/reasoner"),
        (Some(131_072), Some(true))
    );
    assert_eq!(
        catalog_capabilities(&catalog, "a/chat"),
        (Some(32_768), Some(false)),
        "a supported_parameters list without reasoning is a real declaration"
    );
    assert_eq!(
        catalog_capabilities(&catalog, "missing/model"),
        (None, None)
    );
    let vllm = serde_json::json!({ "data": [ { "id": "m", "max_model_len": 8_192 } ] });
    assert_eq!(catalog_capabilities(&vllm, "m"), (Some(8_192), None));
}

#[test]
fn reasoning_rejection_detection_is_conservative() {
    use ReasoningDialect::*;
    assert!(is_reasoning_field_rejection(
        "HTTP 400: Unknown parameter: 'reasoning_effort'",
        OpenAiEffort
    ));
    assert!(is_reasoning_field_rejection(
        "api error: unexpected field `thinking`",
        GlmThinking
    ));
    assert!(is_reasoning_field_rejection(
        "HTTP 422: chat_template_kwargs is not supported",
        QwenEnableThinking
    ));
    assert!(!is_reasoning_field_rejection(
        "HTTP 500: reasoning_effort broke",
        OpenAiEffort
    ));
    assert!(!is_reasoning_field_rejection(
        "HTTP 429: slow down",
        OpenAiEffort
    ));
    assert!(!is_reasoning_field_rejection(
        "HTTP 400: messages required",
        OpenAiEffort
    ));
    assert!(!is_reasoning_field_rejection(
        "HTTP 400: bad thinking",
        OpenAiEffort
    ));
}

#[test]
fn image_part_rejection_learns_zai_text_only_content_type() {
    let zai = "HTTP 400: {\"error\":{\"code\":\"1210\",\"message\":\"messages.content.type is invalid, allowed values: ['text']\"}}";
    assert!(is_image_part_rejection(zai));
    assert!(is_image_part_rejection(
        "HTTP 422: messages.content_type is invalid, allowed values: [\"text\"]"
    ));
    assert!(is_image_part_rejection(
        "api error: content.type is not allowed; allowed values: ['text']"
    ));
    assert!(is_image_part_rejection(
        "HTTP 400: image_url is not supported"
    ));
    assert!(is_image_part_rejection(
        "HTTP 400: messages.content.type is invalid, allowed values: ['text', 'image_url']"
    ));
    assert!(!is_image_part_rejection(
        "HTTP 400: messages.content.type is invalid, allowed values: ['text', 'input_audio']"
    ));
    assert!(!is_image_part_rejection(
        "HTTP 400: messages.content.type is invalid, allowed values: ['text', 'video']"
    ));
    assert!(!is_image_part_rejection(
        "HTTP 500: messages.content.type is invalid, allowed values: ['text']"
    ));
    assert!(!is_image_part_rejection("HTTP 400: messages required"));
    assert!(!is_image_part_rejection(
        "HTTP 400: messages.content.type is invalid"
    ));
}

#[test]
fn unknown_capability_lights_the_think_deck() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "t-unknown-cap",
        "http://127.0.0.1:9/v1",
        "friendly-chat",
        None,
    );
    assert_eq!(
        club.reasoning_levels(),
        vec!["none", "low", "medium", "high"]
    );
    assert_eq!(club.set_reasoning_effort("HIGH").as_deref(), Some("high"));
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
    assert_eq!(club.effort_gate_usage(), EffortGateUsage::default());
}

#[test]
fn backend_rejection_teaches_strips_and_retries() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let rejection = r#"{"error":{"message":"Unknown parameter: 'reasoning_effort'"}}"#;
    let ok = r#"{"choices":[{"message":{"content":"hello"},"finish_reason":"stop"}]}"#;
    let (base, requests, handle) = serve_seq(vec![
        http_response("400 Bad Request", rejection),
        json_response(ok),
    ]);
    let club = HttpClub::new("t-reject-probe", base, "m", None);
    assert_eq!(club.set_reasoning_effort("high").as_deref(), Some("high"));
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("the rejection lesson retries without the field");
    match reply {
        ClubReply::Text(t) => assert_eq!(t, "hello"),
        _ => panic!("expected a text reply"),
    }
    let sent = requests.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].contains("reasoning_effort"));
    assert!(
        !sent[1].contains("reasoning_effort"),
        "the retry must drop the rejected field"
    );
    drop(sent);
    handle.join().unwrap();
    let gate = club.effort_gate_usage();
    assert_eq!(gate.rejections, 1);
    assert!(gate.last.expect("rejection recorded").contains("rejected"));
    assert!(club.reasoning_levels().is_empty());
    assert!(club.set_reasoning_effort("high").is_none());
    assert!(club.reasoning_effort().is_none());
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

fn serve_seq(
    responses: Vec<String>,
) -> (String, Arc<Mutex<Vec<String>>>, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener
        .set_nonblocking(true)
        .expect("fixture listener nonblocking");
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let handle = std::thread::spawn(move || {
        for response in responses {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut sock = loop {
                match listener.accept() {
                    Ok((sock, _)) => break sock,
                    Err(err)
                        if err.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    _ => return,
                }
            };
            let _ = sock.set_nonblocking(false);
            let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = sock.set_write_timeout(Some(Duration::from_secs(1)));
            let req = read_http_request(&mut sock);
            captured.lock().unwrap().push(req);
            let _ = sock.write_all(response.as_bytes());
            let _ = sock.flush();
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf);
        }
    });
    (format!("http://{addr}"), requests, handle)
}

fn truncated_tool_call_response() -> String {
    json_response(
        r#"{"choices":[{"message":{"tool_calls":[{"id":"c1","function":{"name":"shell","arguments":"{\"cmd\":\"l"}}]},"finish_reason":"length"}]}"#,
    )
}

#[test]
fn truncation_retry_escalation_decision() {
    assert_eq!(
        truncation_retry_schedule(Some(8192), true, 65536, 4),
        vec![16384, 32768, 65536]
    );
    assert_eq!(
        truncation_retry_schedule(Some(30000), true, 65536, 4),
        vec![60000, 65536],
        "the hard ceiling ends the ladder instead of repeating 65536"
    );
    assert_eq!(
        truncation_retry_schedule(Some(8192), true, 65536, 99),
        vec![16384, 32768, 65536],
        "attempt count is hard-capped"
    );
    assert_eq!(
        truncation_retry_schedule(Some(8192), true, 65536, 1),
        vec![16384],
        "one retry remains an exact legacy ablation"
    );
    assert!(truncation_retry_schedule(None, true, 65536, 4).is_empty());
    assert!(truncation_retry_schedule(Some(8192), false, 65536, 4).is_empty());
    assert!(truncation_retry_schedule(Some(65536), true, 65536, 4).is_empty());
    assert!(truncation_retry_schedule(Some(70000), true, 65536, 4).is_empty());
}

fn serve_pings_then_answer(ping_ms: u64, requests: usize) -> std::net::SocketAddr {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for _ in 0..requests {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let _ = read_http_request(&mut sock);
            let _ = sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            );
            let mut hung_up = false;
            for _ in 0..ping_ms / 100 {
                if sock.write_all(b": ping\n\n").is_err() {
                    hung_up = true;
                    break;
                }
                let _ = sock.flush();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if !hung_up {
                let _ = sock.write_all(
                b"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n\
                  data: [DONE]\n\n",
            );
                let _ = sock.flush();
            }
        }
    });
    addr
}

#[test]
fn keep_alives_before_the_first_token_never_cut_the_call() {
    let _guard = env_lock();
    {
        let _retry = ScopedEnv::set("ANGEL_HTTP_RETRIES", "0");
        resync_stream_knobs_from_env();
        let addr = serve_pings_then_answer(2_000, 1);
        let club = HttpClub::new("t-first-token", format!("http://{addr}"), "m", None);
        let reply = club
            .chat_streaming(
                &[ChatMsg::user("hi")],
                &[],
                &AtomicBool::new(false),
                &mut |_| {},
            )
            .expect("a model that answers after 2 s of keep-alives is not stalled");
        assert!(
            matches!(reply, ClubReply::Text(ref text) if text == "ok"),
            "{reply:?}"
        );
    }
    resync_stream_knobs_from_env();
}

#[test]
fn truncated_tool_call_recovers_on_the_progressive_retry_ladder() {
    let _guard = env_lock();
    let _max_tokens = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let full = json_response(
        r#"{"choices":[{"message":{"tool_calls":[{"id":"c1","function":{"name":"shell","arguments":"{\"cmd\":\"ls\"}"}}]},"finish_reason":"stop"}]}"#,
    );
    let (base, requests, handle) = serve_seq(vec![
        truncated_tool_call_response(),
        truncated_tool_call_response(),
        full,
    ]);
    let club = HttpClub::new("truncation-retry-probe", base, "m", None).sota_tuned();
    club.stage_inferred_output_budget_for_test(8192);
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("the progressive retries recover the full tool call");
    assert_eq!(
        club.truncation_usage(),
        TruncationUsage {
            episodes: 1,
            retained_partials: 0,
            retries: 2,
            recoveries: 1,
            failures: 0,
        }
    );
    handle.join().unwrap();
    match reply {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args, serde_json::json!({"cmd":"ls"}));
        }
        other => panic!("expected tool calls, got {other:?}"),
    }
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 3, "two retries recover before the hard bound");
    assert!(
        reqs[0].contains("\"max_tokens\":8192"),
        "first request carries the SOTA default: {}",
        reqs[0]
    );
    assert!(
        reqs[1].contains("\"max_tokens\":16384"),
        "the first retry doubles the original cap: {}",
        reqs[1]
    );
    assert!(
        reqs[2].contains("\"max_tokens\":32768"),
        "the second retry quadruples the original cap: {}",
        reqs[2]
    );
}

#[test]
fn structured_tool_call_with_object_arguments_parses_successfully() {
    let response = json_response(
        r#"{"choices":[{"message":{"tool_calls":[{"id":"c1","function":{"name":"shell","arguments":{"command":"ls -la"}}}]},"finish_reason":"stop"}]}"#,
    );
    let (base, _requests, handle) = serve_seq(vec![response]);
    let club = HttpClub::new("object-args-probe", base, "m", None);
    let reply = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect("structured tool call with object args should parse");
    handle.join().unwrap();
    match reply {
        ClubReply::Calls(calls) => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].name, "shell");
            assert_eq!(calls[0].args, serde_json::json!({"command":"ls -la"}));
        }
        other => panic!("expected tool calls with object args, got {other:?}"),
    }
}

#[test]
fn truncation_retry_ladder_is_hard_bounded_and_keeps_the_original_error() {
    let _guard = env_lock();
    let _max_tokens = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let (base, requests, handle) = serve_seq(vec![
        truncated_tool_call_response(),
        truncated_tool_call_response(),
        truncated_tool_call_response(),
        truncated_tool_call_response(),
    ]);
    let club = HttpClub::new("truncation-retry-twice-probe", base, "m", None).sota_tuned();
    club.stage_inferred_output_budget_for_test(8192);
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("exhausted truncation recovery still fails closed");
    assert_eq!(
        club.truncation_usage(),
        TruncationUsage {
            episodes: 1,
            retained_partials: 0,
            retries: 3,
            recoveries: 0,
            failures: 1,
        }
    );
    handle.join().unwrap();
    assert!(
        err.contains("configured request cap was 8192 tokens"),
        "{err}"
    );
    assert_eq!(
        requests.lock().unwrap().len(),
        4,
        "one initial request plus three retries, never a loop"
    );
}

#[test]
fn truncation_retry_disabled_by_env() {
    let _guard = env_lock();
    let key = "ANGEL_TRUNCATION_RETRY";
    let prev = std::env::var_os(key);
    unsafe { std::env::set_var(key, "0") };
    let (base, requests, handle) = serve_seq(vec![truncated_tool_call_response()]);
    let club = HttpClub::new("truncation-retry-off-probe", base, "m", None).sota_tuned();
    let result = club.chat(&[ChatMsg::user("hi")], &[]);
    match prev {
        Some(v) => unsafe { std::env::set_var(key, v) },
        None => unsafe { std::env::remove_var(key) },
    }
    handle.join().unwrap();
    let err = result.expect_err("disabled retry fails closed on the first truncation");
    assert!(
        err.contains("provider/model reached its native output limit"),
        "{err}"
    );
    assert_eq!(requests.lock().unwrap().len(), 1, "no retry when disabled");
    assert_eq!(club.truncation_usage().failures, 1);
}

#[test]
fn truncation_retry_count_env_restores_the_one_retry_control() {
    let _guard = env_lock();
    let _max_tokens = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let key = "ANGEL_TRUNCATION_RETRIES";
    let prev = std::env::var_os(key);
    unsafe { std::env::set_var(key, "1") };
    let (base, requests, handle) = serve_seq(vec![
        truncated_tool_call_response(),
        truncated_tool_call_response(),
    ]);
    let club = HttpClub::new("truncation-retry-count-probe", base, "m", None).sota_tuned();
    club.stage_inferred_output_budget_for_test(8192);
    let result = club.chat(&[ChatMsg::user("hi")], &[]);
    match prev {
        Some(value) => unsafe { std::env::set_var(key, value) },
        None => unsafe { std::env::remove_var(key) },
    }
    handle.join().unwrap();
    assert!(
        result
            .expect_err("one retry remains truncated")
            .contains("configured request cap was 8192 tokens")
    );
    assert_eq!(
        club.truncation_usage(),
        TruncationUsage {
            episodes: 1,
            retained_partials: 0,
            retries: 1,
            recoveries: 0,
            failures: 1,
        }
    );
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains("\"max_tokens\":16384"));
}

#[test]
fn stream_truncation_retries_when_nothing_streamed() {
    let _guard = env_lock();
    let _max_tokens = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let truncated = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n",
    )
    .to_string();
    let full = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"recovered\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n",
    )
    .to_string();
    let (base, requests, handle) = serve_seq(vec![truncated.clone(), truncated, full]);
    let club = HttpClub::new("stream-truncation-retry-probe", base, "m", None).sota_tuned();
    club.stage_inferred_output_budget_for_test(8192);
    let cancel = AtomicBool::new(false);
    let mut deltas = Vec::new();
    let reply = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |d| {
            if let StreamDelta::Content(t) = d {
                deltas.push(t.to_string())
            }
        })
        .expect("empty truncated streams climb the bounded ladder");
    assert_eq!(
        club.truncation_usage(),
        TruncationUsage {
            episodes: 1,
            retained_partials: 0,
            retries: 2,
            recoveries: 1,
            failures: 0,
        }
    );
    handle.join().unwrap();
    match reply {
        ClubReply::Text(t) => assert_eq!(t, "recovered"),
        other => panic!("expected text, got {other:?}"),
    }
    assert_eq!(
        deltas,
        vec!["recovered".to_string()],
        "no duplicated stream output"
    );
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 3, "two blank retries before recovery");
    assert!(
        reqs[1].contains("\"max_tokens\":16384"),
        "the first stream retry doubles the cap: {}",
        reqs[1]
    );
    assert!(reqs[2].contains("\"max_tokens\":32768"));
}

#[test]
fn stream_truncation_never_replays_after_visible_preamble() {
    let _guard = env_lock();
    let partial = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"preparing\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"shell\",\"arguments\":\"{\\\"cmd\\\":\\\"l\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n",
    )
    .to_string();
    let (base, requests, handle) = serve_seq(vec![partial]);
    let club = HttpClub::new("visible-stream-truncation-probe", base, "m", None).sota_tuned();
    let cancel = AtomicBool::new(false);
    let mut deltas = Vec::new();
    let error = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |delta| {
            if let StreamDelta::Content(text) = delta {
                deltas.push(text.to_string());
            }
        })
        .expect_err("a half-written tool call still fails closed");
    handle.join().unwrap();

    assert!(
        error.contains("provider/model reached its native output limit"),
        "{error}"
    );
    assert_eq!(deltas, ["preparing"]);
    assert_eq!(
        requests.lock().unwrap().len(),
        1,
        "visible output forbids replay"
    );
    assert_eq!(
        club.truncation_usage(),
        TruncationUsage {
            episodes: 1,
            retained_partials: 0,
            retries: 0,
            recoveries: 0,
            failures: 1,
        }
    );
}

#[test]
fn per_club_prompt_cache_pin_overrides_detection() {
    let _guard = env_lock();
    let key = "ANGEL_CACHE_PIN_PROBE_PROMPT_CACHE";
    let prev = std::env::var_os(key);
    let prev_explicit = std::env::var_os("ANGEL_PROMPT_CACHE_KEY");
    unsafe { std::env::remove_var("ANGEL_PROMPT_CACHE_KEY") };
    resync_prompt_cache_from_env();
    let club = HttpClub::new("cache-pin-probe", "http://127.0.0.1:9/v1", "m", None);

    unsafe { std::env::set_var(key, "1") };
    resync_prompt_cache_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build pinned-on body");
    let generated_key = body["prompt_cache_key"]
        .as_str()
        .expect("generated cache key is a string")
        .to_string();
    assert!(
        generated_key.starts_with("angel-cache-pin-probe-"),
        "{generated_key}"
    );
    assert!(generated_key.len() <= 64, "{generated_key}");

    let second = HttpClub::new("cache-pin-probe", "http://127.0.0.1:9/v1", "m", None);
    let second_body = second
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build second pinned-on body");
    assert_ne!(
        second_body["prompt_cache_key"], body["prompt_cache_key"],
        "concurrent conversations must not share a cache-routing identity"
    );

    unsafe { std::env::set_var(key, "0") };
    resync_prompt_cache_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build pinned-off body");
    assert!(body.get("prompt_cache_key").is_none(), "{body}");

    unsafe { std::env::set_var("ANGEL_PROMPT_CACHE_KEY", "explicit-key") };
    resync_prompt_cache_from_env();
    let body = club.build_body(&[ChatMsg::user("hi")], &[], false);
    unsafe { std::env::remove_var("ANGEL_PROMPT_CACHE_KEY") };
    resync_prompt_cache_from_env();
    assert_eq!(
        body.expect("build explicit-key body")["prompt_cache_key"],
        serde_json::json!("explicit-key")
    );

    unsafe { std::env::remove_var(key) };
    resync_prompt_cache_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build unpinned body");
    assert!(body.get("prompt_cache_key").is_none(), "{body}");

    match prev {
        Some(v) => unsafe { std::env::set_var(key, v) },
        None => unsafe { std::env::remove_var(key) },
    }
    match prev_explicit {
        Some(v) => unsafe { std::env::set_var("ANGEL_PROMPT_CACHE_KEY", v) },
        None => unsafe { std::env::remove_var("ANGEL_PROMPT_CACHE_KEY") },
    }
    resync_prompt_cache_from_env();
}

#[test]
fn prompt_cache_capability_covers_measured_glm_kimi_and_deepseek_families() {
    let capable = [
        ("glm", "https://api.z.ai/api/coding/paas/v4", "glm-5.2"),
        ("glm", "https://api.z.ai/api/coding/paas/v4", "glm-5.3"),
        (
            "glm",
            "https://api.z.ai/api/coding/paas/v4",
            "glm-5.3-flash",
        ),
        ("kimi", "https://api.kimi.com/coding/v1", "k3"),
        ("deepseek", "https://api.deepseek.com/v1", "deepseek-v4-pro"),
        ("grok-api", "https://api.x.ai/v1", "grok-4.7"),
        ("grok-api", "http://127.0.0.1:39689/v1", "grok-4.7"),
    ];
    for (name, url, model) in capable {
        let club = HttpClub::new(name, url, model, None);
        assert!(
            club.backend_prompt_cache_capable(),
            "{name} must inherit cache-first defaults"
        );
    }
    let unknown = HttpClub::new(
        "longcat",
        "https://api.longcat.chat/openai/v1",
        "LongCat-Flash-Chat",
        None,
    );
    assert!(
        !unknown.backend_prompt_cache_capable(),
        "no measured cache evidence for longcat yet — stay byte-identical"
    );
}

#[test]
fn stream_usage_gate_sends_include_usage_only_when_armed() {
    let _guard = env_lock();
    let global = "ANGEL_STREAM_USAGE";
    let pin = "ANGEL_STREAM_USAGE_PROBE_STREAM_USAGE";
    let prev = [std::env::var_os(global), std::env::var_os(pin)];
    unsafe { std::env::remove_var(global) };
    unsafe { std::env::remove_var(pin) };
    resync_stream_usage_pins_from_env();
    let club = HttpClub::new("stream-usage-probe", "http://127.0.0.1:9/v1", "m", None);

    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build default streaming body");
    assert!(body.get("stream_options").is_none(), "{body}");

    let capable = HttpClub::new(
        "stream-usage-probe",
        "http://127.0.0.1:9/v1",
        "gpt-4o",
        None,
    );
    let body = capable
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build capability-default streaming body");
    assert_eq!(
        body["stream_options"],
        serde_json::json!({ "include_usage": true })
    );
    unsafe { std::env::set_var(global, "0") };
    resync_stream_usage_pins_from_env();
    let body = capable
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build detection-overridden body");
    assert!(body.get("stream_options").is_none(), "{body}");
    unsafe { std::env::remove_var(global) };
    resync_stream_usage_pins_from_env();

    unsafe { std::env::set_var(global, "1") };
    resync_stream_usage_pins_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build armed streaming body");
    assert_eq!(
        body["stream_options"],
        serde_json::json!({ "include_usage": true })
    );
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build armed buffered body");
    assert!(body.get("stream_options").is_none(), "{body}");

    unsafe { std::env::set_var(pin, "0") };
    resync_stream_usage_pins_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build pinned-off body");
    assert!(body.get("stream_options").is_none(), "{body}");

    unsafe { std::env::set_var(global, "0") };
    unsafe { std::env::set_var(pin, "on") };
    resync_stream_usage_pins_from_env();
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("build pinned-on body");
    assert_eq!(
        body["stream_options"],
        serde_json::json!({ "include_usage": true })
    );

    for (key, value) in [global, pin].into_iter().zip(prev) {
        match value {
            Some(v) => unsafe { std::env::set_var(key, v) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
    resync_stream_usage_pins_from_env();
}

#[test]
fn openrouter_claude_marks_only_large_supported_system_prefixes_cacheable() {
    let _guard = env_lock();
    let keys = [
        "ANGEL_OPENROUTER_ANTHROPIC_CACHE",
        "ANGEL_ANTHROPIC_CACHE_PREFIX_FLOOR",
        "ANGEL_ANTHROPIC_CACHE_TTL",
    ];
    let previous = keys.map(std::env::var_os);
    for key in keys {
        unsafe { std::env::remove_var(key) };
    }
    resync_openrouter_anthropic_cache_from_env();

    let openrouter = HttpClub::new(
        "anthropic/claude-sonnet-4.6",
        "https://openrouter.ai/api/v1",
        "anthropic/claude-sonnet-4.6",
        Some("test-key".into()),
    );
    let large = "stable system prefix ".repeat(300);
    let body = openrouter
        .build_body(
            &[ChatMsg::system(large.clone()), ChatMsg::user("fix it")],
            &[],
            false,
        )
        .unwrap();
    assert_eq!(body["messages"][0]["content"][0]["text"], large);
    assert_eq!(
        body["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert!(
        body["messages"][0]["content"][0]["cache_control"]
            .get("ttl")
            .is_none()
    );
    assert_eq!(openrouter.cache_usage().control_requests, 1);

    unsafe { std::env::set_var("ANGEL_ANTHROPIC_CACHE_TTL", "1h") };
    resync_openrouter_anthropic_cache_from_env();
    let one_hour = openrouter
        .build_body(&[ChatMsg::system(large.clone())], &[], false)
        .unwrap();
    assert_eq!(
        one_hour["messages"][0]["content"][0]["cache_control"]["ttl"],
        "1h"
    );
    assert_eq!(openrouter.cache_usage().control_requests, 2);

    unsafe { std::env::set_var("ANGEL_OPENROUTER_ANTHROPIC_CACHE", "0") };
    resync_openrouter_anthropic_cache_from_env();
    let disabled = openrouter
        .build_body(&[ChatMsg::system(large.clone())], &[], false)
        .unwrap();
    assert!(disabled["messages"][0]["content"].is_string());

    unsafe { std::env::remove_var("ANGEL_OPENROUTER_ANTHROPIC_CACHE") };
    resync_openrouter_anthropic_cache_from_env();
    let short = openrouter
        .build_body(&[ChatMsg::system("short")], &[], false)
        .unwrap();
    assert!(short["messages"][0]["content"].is_string());

    let local = HttpClub::new(
        "claude-local",
        "http://127.0.0.1:9/v1",
        "claude-local",
        None,
    );
    let local_body = local
        .build_body(&[ChatMsg::system(large.clone())], &[], false)
        .unwrap();
    assert!(local_body["messages"][0]["content"].is_string());

    let gateway = HttpClub::new(
        "anthropic/claude-haiku-5.5",
        "http://127.0.0.1:9/v1",
        "anthropic/claude-haiku-5.5",
        Some("proxy-secret".into()),
    );
    let gateway_body = gateway
        .build_body(&[ChatMsg::system(large.clone())], &[], false)
        .unwrap();
    assert_eq!(
        gateway_body["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );

    let non_claude = HttpClub::new(
        "openai/gpt-5",
        "https://openrouter.ai/api/v1",
        "openai/gpt-5",
        Some("test-key".into()),
    );
    let non_claude_body = non_claude
        .build_body(&[ChatMsg::system(large)], &[], false)
        .unwrap();
    assert!(non_claude_body["messages"][0]["content"].is_string());

    for (key, value) in keys.into_iter().zip(previous) {
        match value {
            Some(value) => unsafe { std::env::set_var(key, value) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
    resync_openrouter_anthropic_cache_from_env();
}

#[test]
fn openrouter_claude_moving_tail_breakpoint_caches_the_conversation_body() {
    let _guard = env_lock();
    let keys = [
        "ANGEL_OPENROUTER_ANTHROPIC_CACHE",
        "ANGEL_ANTHROPIC_CACHE_PREFIX_FLOOR",
        "ANGEL_ANTHROPIC_CACHE_TTL",
    ];
    let previous = keys.map(std::env::var_os);
    for key in keys {
        unsafe { std::env::remove_var(key) };
    }
    resync_openrouter_anthropic_cache_from_env();

    let openrouter = HttpClub::new(
        "anthropic/claude-sonnet-4.6",
        "https://openrouter.ai/api/v1",
        "anthropic/claude-sonnet-4.6",
        Some("test-key".into()),
    );
    let large = "stable system prefix ".repeat(300);

    let body = openrouter
        .build_body(
            &[
                ChatMsg::system(large.clone()),
                ChatMsg::user("first ask"),
                ChatMsg::assistant("draft answer"),
                ChatMsg::user("now fix it"),
            ],
            &[],
            false,
        )
        .unwrap();
    let messages = body["messages"].as_array().unwrap();
    let last = messages.len() - 1;
    assert_eq!(body["messages"][last]["content"][0]["text"], "now fix it");
    assert_eq!(
        body["messages"][last]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert!(body["messages"][1]["content"].is_string());
    assert!(body["messages"][2]["content"].is_string());
    assert_eq!(openrouter.cache_usage().control_requests, 1);

    let body = openrouter
        .build_body(
            &[
                ChatMsg::system(large.clone()),
                ChatMsg::user("run the tool"),
                ChatMsg::tool("call-1", "tool output line"),
            ],
            &[],
            false,
        )
        .unwrap();
    let messages = body["messages"].as_array().unwrap();
    let tool_index = messages
        .iter()
        .position(|message| message["role"] == "tool")
        .expect("tool message present");
    assert!(body["messages"][tool_index]["content"].is_string());
    let user_index = messages
        .iter()
        .position(|message| message["content"][0]["text"] == "run the tool")
        .expect("user message carries the moving marker");
    assert_eq!(
        body["messages"][user_index]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );

    let short = openrouter
        .build_body(&[ChatMsg::system("short"), ChatMsg::user("hi")], &[], false)
        .unwrap();
    assert!(short["messages"][0]["content"].is_string());
    assert!(short["messages"][1]["content"].is_string());

    for (key, value) in keys.into_iter().zip(previous) {
        match value {
            Some(value) => unsafe { std::env::set_var(key, value) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
    resync_openrouter_anthropic_cache_from_env();
}

#[test]
fn glm_dialect_emits_thinking_block_not_reasoning_effort() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _default = ScopedEnv::unset("ANGEL_GLM_THINKING_DEFAULT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.2",
        None,
    );
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert!(body.get("reasoning_effort").is_none());
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("NONE"))
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "disabled" }));
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "disabled" }));
    assert_eq!(body["clear_thinking"], serde_json::json!(true));
}

#[test]
fn glm_53_flash_keeps_thinking_enabled_and_pins_effort() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _default = ScopedEnv::unset("ANGEL_GLM_THINKING_DEFAULT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm-5.3-flash",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        None,
    );
    assert_eq!(
        club.reasoning_effort().as_deref(),
        Some("low"),
        "flash reports its idle rung `low` when nothing is pinned"
    );
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert_eq!(
        body["reasoning_effort"],
        serde_json::json!("low"),
        "flash idles at `low` (arena 2026-09-06: 28 s median vs 64 s on auto): {body}"
    );
    {
        let _pin = ScopedEnv::set("ANGEL_GLM_FLASH_IDLE_EFFORT", "auto");
        let body = club
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .expect("build body");
        assert_eq!(
            body["reasoning_effort"],
            serde_json::json!("low"),
            "the exact-model calibration outranks the provider idle fallback: {body}"
        );
        assert_eq!(
            club.resolved_model_defaults()["reasoning_effort_source"],
            "table 2026-09-09"
        );
    }
    {
        let _pin = ScopedEnv::set("ANGEL_REASONING_EFFORT", "high");
        resync_reasoning_effort_env_from_env();
        let pinned = HttpClub::new(
            "glm-5.3-flash",
            "https://api.z.ai/api/coding/paas/v4",
            "glm-5.3-flash",
            None,
        );
        let body = pinned
            .build_body(&[ChatMsg::user("hi")], &[], false)
            .expect("build body");
        assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
        assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
        assert_eq!(
            pinned.resolved_model_defaults()["reasoning_effort_source"],
            "env"
        );
    }
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("NONE"))
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert_eq!(body["reasoning_effort"], serde_json::json!("low"));
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("max"))
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert_eq!(body["reasoning_effort"], serde_json::json!("max"));
}

#[test]
fn glm_53_locked_ladder_keeps_max_after_a_glm_52_query() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _default = ScopedEnv::unset("ANGEL_GLM_THINKING_DEFAULT");
    resync_reasoning_effort_env_from_env();
    let glm52 = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.2",
        None,
    );
    let glm53 = HttpClub::new(
        "glm-5.3",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3",
        None,
    );
    let flash = HttpClub::new(
        "glm-5.3-flash",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        None,
    );
    let glm54 = HttpClub::new(
        "glm-5.4",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.4",
        None,
    );
    assert_eq!(glm52.reasoning_levels(), vec!["none", "high"]);
    assert!(glm52.set_reasoning_effort("max").is_none());
    assert_eq!(glm53.reasoning_levels(), vec!["low", "high", "max"]);
    assert_eq!(flash.reasoning_levels(), vec!["low", "high", "max"]);
    assert_eq!(glm54.reasoning_levels(), vec!["low", "high", "max"]);
    assert_eq!(glm53.set_reasoning_effort("max").as_deref(), Some("max"));
    assert_eq!(flash.set_reasoning_effort("max").as_deref(), Some("max"));
    assert_eq!(glm54.set_reasoning_effort("max").as_deref(), Some("max"));
}

#[test]
fn glm_54_keeps_thinking_enabled_and_idles_at_low() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _default = ScopedEnv::unset("ANGEL_GLM_THINKING_DEFAULT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm-5.4",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.4",
        None,
    );
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
    assert_eq!(
        body["clear_thinking"],
        serde_json::json!(true),
        "kept thinking is GLM-5.4's own default; angelX spells out the clearing it was built on"
    );
    assert_eq!(
        body["reasoning_effort"],
        serde_json::json!("low"),
        "glm-5.4 idles on its lightest rung, the one that measured 0 reasoning tokens: {body}"
    );
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("NONE"))
        .expect("build body");
    assert_eq!(
        body["thinking"],
        serde_json::json!({ "type": "enabled" }),
        "z.ai takes `disabled` from glm-5.4 and thinks anyway, so `none` is the lightest rung: {body}"
    );
    assert_eq!(body["reasoning_effort"], serde_json::json!("low"));
    for rung in ["high", "max"] {
        let body = club
            .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some(rung))
            .expect("build body");
        assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
        assert_eq!(body["reasoning_effort"], serde_json::json!(rung));
    }
}

#[test]
fn glm_preserved_thinking_replays_reasoning_and_clears_false() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _preserved = ScopedEnv::set("ANGEL_GLM_PRESERVED_THINKING", "1");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm-5.3-flash",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        None,
    )
    .with_provider_contract(ProviderContract::Glm);

    let mut asst = ChatMsg::assistant_calls(vec![ToolCall {
        id: "call_1".into(),
        name: "read_file".into(),
        args: serde_json::json!({"path": "/app/a.py"}),
    }]);
    asst.private_reasoning = Some("step-by-step trace".into());
    let msgs = vec![
        ChatMsg::user("inspect /app/a.py"),
        asst,
        ChatMsg::tool("call_1", "print(42)"),
    ];
    let tools = vec![ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object"}),
    }];
    let body = club
        .build_body_with_effort(&msgs, &tools, true, Some("max"))
        .expect("build body");
    assert_eq!(
        body["thinking"],
        serde_json::json!({ "type": "enabled", "clear_thinking": false })
    );
    assert_eq!(body["clear_thinking"], serde_json::json!(false));
    assert_eq!(body["reasoning_effort"], serde_json::json!("max"));
    assert_eq!(
        body["messages"][1]["reasoning_content"],
        serde_json::json!("step-by-step trace")
    );
}

#[test]
fn qwen3_dialect_toggles_enable_thinking() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_ATLAS_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_ATLAS_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("gpubox", "http://127.0.0.1:9/v1", "qwen3.6-27b", None);
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(
        body["chat_template_kwargs"]["enable_thinking"],
        serde_json::json!(true)
    );
    assert!(body.get("reasoning_effort").is_none());
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("none"))
        .expect("build body");
    assert_eq!(
        body["chat_template_kwargs"]["enable_thinking"],
        serde_json::json!(false)
    );
}

#[test]
fn treebeard_defaults_to_qwen_thinking_off() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_QWEN38_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_QWEN38_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new("qwen38", "http://127.0.0.1:8001/v1", "treebeard", None);

    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(
        body["chat_template_kwargs"]["enable_thinking"],
        serde_json::json!(false)
    );
    assert!(body.get("reasoning_effort").is_none());

    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(
        body["chat_template_kwargs"]["enable_thinking"],
        serde_json::json!(true)
    );
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn dialect_env_override_forces_openai_spelling() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::set("ANGEL_GLM_REASONING_DIALECT", "openai");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.2",
        None,
    );
    let body = club
        .build_body_with_effort(&[ChatMsg::user("hi")], &[], false, Some("high"))
        .expect("build body");
    assert_eq!(body["reasoning_effort"], serde_json::json!("high"));
    assert!(body.get("thinking").is_none());
}

#[test]
fn glm_dialect_is_capability_truth_over_name_substring_metadata() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_GLM_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_GLM_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    resync_reasoning_effort_env_from_env();
    let club = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.2",
        None,
    );
    club.inject_metadata_for_tests(Metadata {
        supports_reasoning: Some(false),
        ..Default::default()
    });
    assert_eq!(club.reasoning_levels(), vec!["none", "high"]);
    assert!(
        club.set_reasoning_effort("medium").is_none(),
        "binary dialect offers two honest rungs"
    );
    assert_eq!(club.set_reasoning_effort("HIGH").as_deref(), Some("high"));
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("build body");
    assert_eq!(body["thinking"], serde_json::json!({ "type": "enabled" }));
}

#[test]
fn econ_contract_keeps_extraction_provider_native_by_default() {
    let _guard = env_lock();
    let _cave = ScopedEnv::set("ANGEL_SOTA_CAVEMAN", "0");
    let _econ = ScopedEnv::unset("ANGEL_ECON");
    let _cap = ScopedEnv::unset("ANGEL_ECON_EXTRACT_MAX_TOKENS");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _stop = ScopedEnv::unset("ANGEL_STOP_SEQS");
    resync_max_tokens_env_from_env();
    let ask = "Summarize the failures as json with fields host and cause. \
               Do not include any additional explanation.";
    let tuned = HttpClub::new("econ-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = tuned
        .build_body(&[ChatMsg::user(ask)], &[], false)
        .expect("tuned body");
    let msgs = body["messages"].as_array().expect("messages");
    let last = msgs.last().expect("nonempty");
    assert_eq!(
        last["role"], "system",
        "contract splices at the tail: {body}"
    );
    assert!(
        last["content"]
            .as_str()
            .unwrap_or_default()
            .contains("angelX output contract"),
        "{body}"
    );
    assert!(body.get("max_tokens").is_none(), "{body}");

    let plain = HttpClub::new("econ-plain-probe", "http://127.0.0.1:9/v1", "m", None);
    let body = plain
        .build_body(&[ChatMsg::user(ask)], &[], false)
        .expect("plain body");
    assert_eq!(
        body["messages"].as_array().expect("messages").len(),
        1,
        "local fleet body must stay byte-identical: {body}"
    );
    assert!(body.get("max_tokens").is_none(), "{body}");
}

#[test]
fn econ_extraction_cap_requires_an_explicit_operator_value() {
    let _guard = env_lock();
    let _econ = ScopedEnv::unset("ANGEL_ECON");
    let _cap = ScopedEnv::set("ANGEL_ECON_EXTRACT_MAX_TOKENS", "4096");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let ask = "Summarize the failures as json with fields host and cause. \
               Do not include any additional explanation.";
    let tuned =
        HttpClub::new("econ-explicit-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = tuned
        .build_body(&[ChatMsg::user(ask)], &[], false)
        .expect("tuned body");
    assert_eq!(body["max_tokens"], serde_json::json!(4096), "{body}");
}

#[test]
fn econ_leaves_prose_asks_provider_native() {
    let _guard = env_lock();
    let _econ = ScopedEnv::unset("ANGEL_ECON");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _stop = ScopedEnv::unset("ANGEL_STOP_SEQS");
    resync_max_tokens_env_from_env();
    let tuned = HttpClub::new("econ-prose-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    let body = tuned
        .build_body(
            &[ChatMsg::user(
                "Explain the tradeoffs between LoRA and full fine-tuning.",
            )],
            &[],
            false,
        )
        .expect("body");
    assert!(body.get("max_tokens").is_none(), "{body}");
    assert!(
        !body["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .any(|m| m["content"]
                .as_str()
                .unwrap_or_default()
                .contains("angelX output contract")),
        "{body}"
    );
}

#[test]
fn stop_seqs_env_applies_per_club() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_STOP_SEQS");
    let _per = ScopedEnv::set("ANGEL_STOP_PROBE_STOP_SEQS", "###,\\n\\n");
    let club = HttpClub::new("stop-probe", "http://127.0.0.1:9/v1", "m", None);
    let body = club
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("body");
    assert_eq!(body["stop"], serde_json::json!(["###", "\n\n"]), "{body}");
}

#[test]
fn optimizer_dup_scopes_to_free_declared_nonreasoning() {
    let _guard = env_lock();
    let _cave = ScopedEnv::set("ANGEL_SOTA_CAVEMAN", "0");
    let _dup = ScopedEnv::unset("ANGEL_OPT_DUP");
    let _cap = ScopedEnv::unset("ANGEL_OPT_DUP_MAX_CHARS");
    let meta = Metadata {
        supports_reasoning: Some(false),
        ..Default::default()
    };
    let free = HttpClub::new("dup-probe", "http://127.0.0.1:9/v1", "m", None);
    free.inject_metadata_for_tests(meta);
    let body = free
        .build_body(
            &[ChatMsg::user("what is the capital of France?")],
            &[],
            false,
        )
        .expect("body");
    let msgs = body["messages"].as_array().expect("messages");
    assert_eq!(
        msgs.len(),
        2,
        "free non-reasoning link repeats the ask: {body}"
    );
    assert_eq!(msgs[0]["content"], msgs[1]["content"], "{body}");

    let paid = HttpClub::new("dup-paid-probe", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    paid.inject_metadata_for_tests(meta);
    let body = paid
        .build_body(
            &[ChatMsg::user("what is the capital of France?")],
            &[],
            false,
        )
        .expect("body");
    let users = body["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter(|m| m["role"] == "user")
        .count();
    assert_eq!(users, 1, "duplication costs money on metered links: {body}");

    let unknown = HttpClub::new("dup-unknown-probe", "http://127.0.0.1:9/v1", "m", None);
    let body = unknown
        .build_body(&[ChatMsg::user("hi")], &[], false)
        .expect("body");
    assert_eq!(
        body["messages"].as_array().expect("messages").len(),
        1,
        "undeclared capability never duplicates on a guess: {body}"
    );
}

#[test]
fn judge_json_parses_and_reasoning_provisions_nothing() {
    let d = parse_judge_json(
        r#"Sure: {"task":"extraction","max_tokens":512,"contract":"Emit only the CSV rows.","stop":["\n\n"]}"#,
    )
    .expect("directive");
    assert_eq!(d.max_tokens, Some(512));
    let contract = d.contract.as_deref().unwrap_or_default();
    assert!(
        contract.contains("angelX output contract") && contract.contains("Emit only the CSV rows."),
        "{contract}"
    );
    assert_eq!(d.stop, vec!["\n\n".to_string()]);

    let r = parse_judge_json(r#"{"task":"reasoning","max_tokens":9000}"#).expect("directive");
    assert_eq!(r, ProvisionDirective::default());
    assert!(parse_judge_json("no json here").is_none());
}

#[test]
fn econ_squeeze_ws_collapses_padding_but_never_code() {
    assert_eq!(
        econ_squeeze_ws("a  \n\n\n\nb\n"),
        Some("a\n\nb\n".to_string())
    );
    assert_eq!(econ_squeeze_ws("a\n\nb"), None);
    assert!(econ_squeeze_ws("pad   \n\n\n\n```\nx\n```\n").is_none());
}

#[test]
fn effort_scoped_club_cannot_be_overridden_by_a_nested_per_call_request() {
    struct EffortWireRecorder {
        seen: Mutex<Vec<Option<String>>>,
        levels: Vec<String>,
    }

    impl Club for EffortWireRecorder {
        fn respond(&self, _prompt: &str) -> Result<String, String> {
            Ok("unused".to_string())
        }

        fn label(&self) -> &str {
            "effort-wire-recorder"
        }

        fn reasoning_levels(&self) -> &[String] {
            &self.levels
        }

        fn chat_with_effort(
            &self,
            _messages: &[ChatMsg],
            _tools: &[ToolDef],
            effort: Option<&str>,
        ) -> Result<ClubReply, String> {
            self.seen.lock().unwrap().push(effort.map(str::to_string));
            Ok(ClubReply::Text("ok".to_string()))
        }
    }

    let inner = Arc::new(EffortWireRecorder {
        seen: Mutex::new(Vec::new()),
        levels: vec!["low".to_string(), "high".to_string()],
    });
    let (scoped, applied) = scoped_reasoning_effort(Arc::clone(&inner) as Arc<dyn Club>, "low");
    assert_eq!(applied.as_deref(), Some("low"));

    scoped
        .chat_with_effort(&[ChatMsg::user("nested")], &[], Some("high"))
        .expect("scoped request completes");
    assert_eq!(
        inner.seen.lock().unwrap().as_slice(),
        &[Some("low".to_string())],
        "the immutable seat pin must win on the wire"
    );
    assert_eq!(
        scoped.route_identity().reasoning_effort.as_deref(),
        Some("low")
    );
    assert_eq!(
        scoped.resolved_route_identity().reasoning_effort.as_deref(),
        Some("low")
    );
}

#[test]
fn reasoning_only_stream_retries_with_the_empty_reply_cue() {
    let _guard = env_lock();
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let server = std::thread::spawn(move || {
        let responses: [&str; 2] = [
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"<think>only thought\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\" but never answered\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: [DONE]\n\n",
            ),
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"the direct answer\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: [DONE]\n\n",
            ),
        ];
        for response in responses {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            captured.lock().unwrap().push(read_http_request(&mut sock));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                 Connection: close\r\n\r\n{response}"
            );
            let _ = sock.write_all(resp.as_bytes());
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf);
        }
    });

    let club = HttpClub::new("test-ro", format!("http://{addr}"), "m", None);
    let cancel = AtomicBool::new(false);
    let reply = club
        .chat_streaming(&[ChatMsg::user("hi")], &[], &cancel, &mut |_| {})
        .expect("the direct-answer retry must recover the reply");
    server.join().unwrap();

    match reply {
        ClubReply::Text(t) => assert_eq!(t, "the direct answer"),
        other => panic!("expected text reply, got {other:?}"),
    }
    let reqs = requests.lock().unwrap();
    assert_eq!(
        reqs.len(),
        2,
        "exactly one retry after a reasoning-only stream"
    );
    let body = |raw: &str| {
        raw.split_once("\r\n\r\n")
            .and_then(|(_, body)| serde_json::from_str::<serde_json::Value>(body).ok())
            .expect("request JSON")
    };
    let (first, retry) = (body(&reqs[0]), body(&reqs[1]));
    let first_messages = first["messages"].as_array().expect("first messages");
    let retry_messages = retry["messages"].as_array().expect("retry messages");
    assert_eq!(retry_messages.len(), first_messages.len() + 1);
    assert_eq!(
        &retry_messages[..first_messages.len()],
        first_messages.as_slice()
    );
    let cue = retry_messages.last().unwrap();
    assert_eq!(cue["role"], "user");
    assert_eq!(cue["content"], "⠭⠛");
}

#[test]
fn reasoning_only_buffered_reply_retries_once_then_fails_closed() {
    let _guard = env_lock();
    let reasoning_only = json_response(
        r#"{"choices":[{"message":{"role":"assistant","content":"<think>why</think>"},"finish_reason":"stop"}]}"#,
    );
    let (url, requests, handle) = serve_seq(vec![reasoning_only.clone(), reasoning_only]);
    let club = HttpClub::new("test-ro2", url, "m", None);
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("two reasoning-only replies must fail closed");
    handle.join().unwrap();
    assert!(
        err.contains("reasoning but no answer"),
        "the original reasoning-only error must surface: {err}"
    );
    let reqs = requests.lock().unwrap();
    assert_eq!(
        reqs.len(),
        2,
        "exactly one retry attempt, then the original error"
    );
    assert!(
        reqs[1].contains("⠭⠛"),
        "the retry body must carry the direct-answer route"
    );
}

#[test]
fn vllm_reasoning_only_buffered_reply_retries_once_then_fails_closed() {
    let _guard = env_lock();
    let reasoning_only = json_response(
        r#"{"choices":[{"message":{"role":"assistant","reasoning":"working","content":null},"finish_reason":"stop"}]}"#,
    );
    let (url, requests, handle) = serve_seq(vec![reasoning_only.clone(), reasoning_only]);
    let club = HttpClub::new("test-vllm-reasoning", url, "m", None);
    let error = club.chat(&[ChatMsg::user("hi")], &[]).unwrap_err();
    handle.join().unwrap();
    assert!(error.contains("reasoning but no answer"), "{error}");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains("⠭⠛"));
}

#[test]
fn vllm_reasoning_buffered_answer_preserves_literal_tags() {
    let _guard = env_lock();
    let reply = json_response(
        r#"{"choices":[{"message":{"role":"assistant","reasoning":"working","content":"<think>literal documentation</think>"},"finish_reason":"stop"}]}"#,
    );
    let (url, requests, handle) = serve_seq(vec![reply]);
    let club = HttpClub::new("test-vllm-reasoning", url, "m", None);
    match club.chat(&[ChatMsg::user("hi")], &[]).unwrap() {
        ClubReply::Text(text) => assert_eq!(text, "<think>literal documentation</think>"),
        other => panic!("expected an answer, got {other:?}"),
    }
    handle.join().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn reasoning_only_retry_disabled_by_env() {
    let _guard = env_lock();
    let _knob = ScopedEnv::set("ANGEL_REASONING_ONLY_RETRY", "0");
    let reasoning_only = json_response(
        r#"{"choices":[{"message":{"role":"assistant","content":"<think>why</think>"},"finish_reason":"stop"}]}"#,
    );
    let (url, requests, handle) = serve_seq(vec![reasoning_only]);
    let club = HttpClub::new("test-ro3", url, "m", None);
    let err = club
        .chat(&[ChatMsg::user("hi")], &[])
        .expect_err("reasoning-only reply must still error when recovery is off");
    handle.join().unwrap();
    assert!(err.contains("reasoning but no answer"), "{err}");
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn learned_output_budget_only_raises_inferred_defaults() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _per = ScopedEnv::unset("ANGEL_BUDGET_LEARN_PROBE_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let club = HttpClub::new("budget-learn-probe", "http://127.0.0.1:9/v1", "m", None);
    let messages = [ChatMsg::user("long tool turn")];
    club.learn_output_budget(32_768);
    assert!(
        club.build_body(&messages, &[], false)
            .unwrap()
            .get("max_tokens")
            .is_none()
    );
    {
        let _saved = ScopedEnv::set("ANGEL_BUDGET_LEARN_PROBE_MAX_TOKENS", "8192");
        resync_max_tokens_env_from_env();
        assert_eq!(
            club.build_body(&messages, &[], false).unwrap()["max_tokens"],
            8192
        );
    }
    resync_max_tokens_env_from_env();
    club.stage_inferred_output_budget_for_test(8192);
    assert_eq!(
        club.build_body(&messages, &[], false).unwrap()["max_tokens"],
        32768
    );
    club.learn_output_budget(16_384);
    club.stage_inferred_output_budget_for_test(8192);
    assert_eq!(
        club.build_body(&messages, &[], false).unwrap()["max_tokens"],
        32768
    );
}

#[test]
fn glm_provider_namespace_survives_model_labels_and_custom_endpoints() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
    let _key = ScopedEnv::set("ANGEL_GLM_KEY", "owned-fixture-key");
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "4096");
    let _cap = ScopedEnv::set("ANGEL_GLM_MAX_TOKENS", "1024");
    let _old_label_cap = ScopedEnv::set("ANGEL_GLM_5_3_FLASH_MAX_TOKENS", "777");
    resync_max_tokens_env_from_env();
    for endpoint in [
        "https://api.z.ai/api/coding/paas/v4",
        "https://open.bigmodel.cn/api/paas/v4",
        "http://127.0.0.1:9/private-gateway",
    ] {
        let _url = ScopedEnv::set("ANGEL_GLM_URL", endpoint);
        for model in ["glm-5.3-flash", "private/custom-glm"] {
            let _model = ScopedEnv::set("ANGEL_GLM_MODEL", model);
            let links = optional_glm_http_clubs();
            let club = &links[0].1;
            assert_eq!(links[0].0, "glm");
            assert_eq!(club.label(), model);
            assert_eq!(club.model_identity().as_deref(), Some(model));
            for (_, club, _) in &links {
                assert_eq!(club.env_namespace(), Some("GLM"));
                let budget = crate::agent::harness::TaskOutputBudget::from_route_metadata(
                    &club.route_metadata(),
                );
                let encoded = serde_json::to_value(budget).unwrap();
                assert_eq!(encoded["policy"], "explicit");
                assert_eq!(encoded["tokens"], 1024);
                assert_eq!(encoded["source"], "per-club-env");
                assert_eq!(encoded["provenance"], "ANGEL_GLM_MAX_TOKENS");
            }
        }
    }
}

#[test]
fn glm_provider_namespace_keeps_global_and_native_budget_fallback() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
    let _key = ScopedEnv::set("ANGEL_GLM_KEY", "owned-fixture-key");
    let _url = ScopedEnv::set("ANGEL_GLM_URL", "http://127.0.0.1:9/v1");
    let _model = ScopedEnv::set("ANGEL_GLM_MODEL", "glm-5.3-flash");
    let _cap = ScopedEnv::unset("ANGEL_GLM_MAX_TOKENS");
    let _old = ScopedEnv::unset("ANGEL_GLM_5_3_FLASH_MAX_TOKENS");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    assert_eq!(
        optional_glm_http_clubs()[0]
            .1
            .route_metadata()
            .output_budget,
        OutputBudgetPolicy::ProviderNative
    );
    {
        let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "2048");
        resync_max_tokens_env_from_env();
        assert_eq!(
            optional_glm_http_clubs()[0]
                .1
                .route_metadata()
                .output_budget,
            OutputBudgetPolicy::Explicit {
                tokens: 2048,
                source: OutputBudgetSource::GlobalEnv
            }
        );
    }
}

#[test]
fn glm_provider_namespace_reaches_actual_local_request_body() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let _guard = env_lock();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "glm");
    let _key = ScopedEnv::set("ANGEL_GLM_KEY", "owned-fixture-key");
    let _url = ScopedEnv::set("ANGEL_GLM_URL", &format!("http://{address}/v1"));
    let _model = ScopedEnv::set("ANGEL_GLM_MODEL", "glm-5.3-flash");
    let _cap = ScopedEnv::set("ANGEL_GLM_MAX_TOKENS", "1024");
    let _old = ScopedEnv::unset("ANGEL_GLM_5_3_FLASH_MAX_TOKENS");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _retry = ScopedEnv::set("ANGEL_HTTP_RETRIES", "0");
    resync_max_tokens_env_from_env();
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "no owned local request arrived");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("owned listener failed: {error}"),
            }
        };
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let (head_end, content_length) = loop {
            let mut chunk = [0_u8; 4096];
            let read = socket.read(&mut chunk).unwrap();
            assert!(read > 0);
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&bytes[..end]);
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap();
                break (end + 4, length);
            }
            assert!(bytes.len() < 65536);
        };
        while bytes.len() < head_end + content_length {
            let mut chunk = [0_u8; 4096];
            let read = socket.read(&mut chunk).unwrap();
            assert!(read > 0);
            bytes.extend_from_slice(&chunk[..read]);
        }
        let body: serde_json::Value =
            serde_json::from_slice(&bytes[head_end..head_end + content_length]).unwrap();
        let response = r#"{"choices":[{"message":{"role":"assistant","content":"owned"},"finish_reason":"stop"}]}"#;
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", response.len(), response).unwrap();
        body
    });
    let links = optional_glm_http_clubs();
    let reply = links[0]
        .1
        .chat(&[ChatMsg::user("owned local request")], &[]);
    let body = server.join().unwrap();
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(body["model"], "glm-5.3-flash");
    assert_eq!(body["max_tokens"], 1024);
}

#[test]
fn output_budget_configured_openrouter_namespace_reaches_wire_and_task_receipt() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "openrouter");
    let _key = ScopedEnv::set("ANGEL_OPENROUTER_KEY", "owned-fixture-key");
    let _model = ScopedEnv::set("ANGEL_OPENROUTER_MODEL", "glm-5.3-flash");
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "4096");
    let _cap = ScopedEnv::set("ANGEL_OPENROUTER_MAX_TOKENS", "8192");
    let _label_cap = ScopedEnv::set("ANGEL_GLM_5_3_FLASH_MAX_TOKENS", "777");
    let _retry = ScopedEnv::set("ANGEL_HTTP_RETRIES", "0");
    resync_max_tokens_env_from_env();
    let (url, requests, server) = serve_seq(vec![json_response(
        r#"{"choices":[{"message":{"content":"owned answer"},"finish_reason":"stop"}]}"#,
    )]);
    let _url = ScopedEnv::set("ANGEL_OPENROUTER_URL", &url);
    let links = optional_openrouter_http_clubs();
    let club = &links[0].1;
    club.chat(&[ChatMsg::user("owned task")], &[]).unwrap();
    server.join().unwrap();
    let requests = requests.lock().unwrap();
    assert!(
        requests[0].contains("\"max_tokens\":8192"),
        "selected seat cap must reach wire"
    );
    let encoded = serde_json::to_value(
        crate::agent::harness::TaskOutputBudget::from_route_metadata(&club.route_metadata()),
    )
    .unwrap();
    assert_eq!(encoded["tokens"], 8192);
    assert_eq!(encoded["provenance"], "ANGEL_OPENROUTER_MAX_TOKENS");
    assert_eq!(club.env_namespace(), Some("OPENROUTER"));
    assert_eq!(club.model_identity().as_deref(), Some("glm-5.3-flash"));
}

#[test]
fn output_budget_operator_cap_survives_previously_learned_growth() {
    let _guard = env_lock();
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "8192");
    resync_max_tokens_env_from_env();
    let club = HttpClub::new("hard-cap-owned", "http://127.0.0.1:9/v1", "m", None);
    club.learn_output_budget(32768);
    let body = club
        .build_body(&[ChatMsg::user("owned task")], &[], false)
        .unwrap();
    assert_eq!(
        body["max_tokens"], 8192,
        "learning cannot override operator authority"
    );
    assert_eq!(
        club.route_metadata().output_budget,
        OutputBudgetPolicy::Explicit {
            tokens: 8192,
            source: OutputBudgetSource::GlobalEnv
        }
    );
}

fn output_budget_truncation_control(streaming: bool, extraction: bool) {
    let _guard = env_lock();
    let _global = if extraction {
        ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS")
    } else {
        ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "8192")
    };
    let _extract = ScopedEnv::set("ANGEL_ECON_EXTRACT_MAX_TOKENS", "8192");
    let _econ = ScopedEnv::set("ANGEL_ECON", "1");
    let _retry = ScopedEnv::set("ANGEL_HTTP_RETRIES", "0");
    let _trunc = ScopedEnv::set("ANGEL_TRUNCATION_RETRY", "1");
    resync_max_tokens_env_from_env();
    let response = if streaming {
        concat!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            "data: [DONE]\n\n"
        )
        .into()
    } else {
        truncated_tool_call_response()
    };
    let (url, requests, server) = serve_seq(vec![response]);
    let club = HttpClub::new("hard-cap-owned", url, "m", None).sota_tuned();
    let messages = [ChatMsg::user(if extraction {
        "Return only the JSON, nothing else"
    } else {
        "owned task"
    })];
    let result = if streaming {
        club.chat_streaming(&messages, &[], &AtomicBool::new(false), &mut |_| {})
    } else {
        club.chat(&messages, &[])
    };
    server.join().unwrap();
    assert!(
        result
            .unwrap_err()
            .contains("configured request cap was 8192 tokens")
    );
    assert_eq!(
        club.truncation_usage().retries,
        0,
        "no automatic request may exceed the operator ceiling"
    );
    assert_eq!(requests.lock().unwrap().len(), 1);
    assert!(requests.lock().unwrap()[0].contains("\"max_tokens\":8192"));
}

#[test]
fn output_budget_explicit_nonstream_truncation_never_inflates() {
    output_budget_truncation_control(false, false);
}
#[test]
fn output_budget_explicit_stream_truncation_never_inflates() {
    output_budget_truncation_control(true, false);
}
#[test]
fn output_budget_explicit_extraction_truncation_never_inflates() {
    output_budget_truncation_control(false, true);
}

#[test]
fn output_budget_openrouter_native_and_global_fallback_keep_configured_model() {
    let _guard = env_lock();
    let _enabled = ScopedEnv::set("ANGEL_API_CLUBS", "openrouter");
    let _key = ScopedEnv::set("ANGEL_OPENROUTER_KEY", "owned-fixture-key");
    let _url = ScopedEnv::set("ANGEL_OPENROUTER_URL", "http://127.0.0.1:9/v1");
    let _model = ScopedEnv::set("ANGEL_OPENROUTER_MODEL", "private/custom-model");
    let _cap = ScopedEnv::unset("ANGEL_OPENROUTER_MAX_TOKENS");
    let _label = ScopedEnv::set("ANGEL_PRIVATE_CUSTOM_MODEL_MAX_TOKENS", "777");
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    let links = optional_openrouter_http_clubs();
    assert_eq!(
        links[0].1.route_metadata().output_budget,
        OutputBudgetPolicy::ProviderNative
    );
    assert_eq!(
        links[0].1.model_identity().as_deref(),
        Some("private/custom-model")
    );
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "4096");
    resync_max_tokens_env_from_env();
    assert_eq!(
        links[0].1.route_metadata().output_budget,
        OutputBudgetPolicy::Explicit {
            tokens: 4096,
            source: OutputBudgetSource::GlobalEnv
        }
    );
}

#[test]
fn output_budget_extraction_limit_outranks_judge_and_learned_defaults() {
    let _guard = env_lock();
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    let _extract = ScopedEnv::set("ANGEL_ECON_EXTRACT_MAX_TOKENS", "1024");
    let _econ = ScopedEnv::set("ANGEL_ECON", "1");
    resync_max_tokens_env_from_env();
    let club = HttpClub::new("extract-owned", "http://127.0.0.1:9/v1", "m", None).sota_tuned();
    club.learn_output_budget(32768);
    club.stage_inferred_output_budget_for_test(16384);
    let ask = [ChatMsg::user("Return only the JSON, nothing else")];
    assert_eq!(
        club.build_body(&ask, &[], false).unwrap()["max_tokens"],
        1024
    );
    club.stage_inferred_output_budget_for_test(16384);
    let already = [ChatMsg::system("angelX output contract"), ask[0].clone()];
    assert_eq!(
        club.build_body(&already, &[], false).unwrap()["max_tokens"],
        1024
    );
}

fn provider_recovery_server(
    responses: Vec<(String, bool)>,
) -> (
    String,
    Arc<AtomicBool>,
    Arc<std::sync::atomic::AtomicUsize>,
    std::thread::JoinHandle<()>,
) {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let stopped = Arc::clone(&stop);
    let count = Arc::clone(&hits);
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        while !stopped.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            let mut socket = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(error) => panic!("owned provider accept: {error}"),
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let _ = read_http_request(&mut socket);
            let index = count.fetch_add(1, Ordering::SeqCst);
            let Some((response, pings)) = responses.get(index) else {
                let _ = socket.write_all(b"HTTP/1.1 500 Unexpected retry\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            };
            if socket.write_all(response.as_bytes()).is_err() {
                continue;
            }
            let _ = socket.flush();
            if *pings {
                for _ in 0..40 {
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    if socket.write_all(b": ping\n\n").is_err() {
                        break;
                    }
                    let _ = socket.flush();
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });
    (base, stop, hits, server)
}

struct ProviderRecoveryKnobs;
impl Drop for ProviderRecoveryKnobs {
    fn drop(&mut self) {
        resync_stream_knobs_from_env();
    }
}

#[test]
fn provider_recovery_glm_keepalive_partial_prose_is_marked_interrupted() {
    let _lock = env_lock();
    let _restore = ProviderRecoveryKnobs;
    let _retries = ScopedEnv::set("ANGEL_HTTP_RETRIES", "0");
    resync_stream_knobs_from_env();
    let body = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"partial answer\"}}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2,\"prompt_tokens_details\":{\"cached_tokens\":4}}}\n\n"
    );
    let (base, stop, hits, server) = provider_recovery_server(vec![(body.into(), true)]);
    let club = HttpClub::new("glm", base, "glm-5.3-flash", None);
    let before = club.usage_accounting();
    let began = std::time::Instant::now();
    let (reply, visible) = run_stream(&club, &AtomicBool::new(false));
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert!(began.elapsed() < Duration::from_secs(4));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let error = reply.expect_err("interrupted prose must fail transport");
    assert!(error.starts_with(INCOMPLETE_STREAM_ERR));
    assert!(error.contains("partial answer"));
    assert!(
        visible.contains("provider stream ended before completion"),
        "live partial looked complete: {visible}"
    );
    let usage = crate::agent::harness::task_usage_delta(before, club.usage_accounting()).unwrap();
    assert_eq!(
        (usage.attempts, usage.input, usage.output, usage.cache_read),
        (1, Some(7), Some(2), Some(4))
    );
    assert_eq!(
        usage.total_prompt,
        Some(7),
        "Chat Completions prompt includes cached tokens on loopback"
    );
}

#[test]
fn provider_recovery_glm_cut_tool_is_not_replayed_and_next_call_is_clean() {
    let _lock = env_lock();
    let _retry = ScopedEnv::set("ANGEL_HTTP_RETRIES", "2");
    let first = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"cut\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2}}\n\n"
    );
    let second = concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"fresh\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"owned.txt\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":3}}\n\n",
        "data: [DONE]\n\n"
    );
    let (base, stop, hits, server) =
        provider_recovery_server(vec![(first.into(), false), (second.into(), false)]);
    let club = HttpClub::new("glm", base, "glm-5.3-flash", None);
    let before = club.usage_accounting();
    let first_reply = club.chat_streaming(
        &[ChatMsg::user("owned tool request")],
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    );
    let first_hits = hits.load(Ordering::SeqCst);
    let second_reply = club.chat_streaming(
        &[ChatMsg::user("fresh operator retry")],
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    );
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert!(
        first_reply
            .unwrap_err()
            .contains("incomplete tool call discarded")
    );
    assert_eq!(
        first_hits, 1,
        "partial tool output must not trigger hidden replay"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let ClubReply::Calls(calls) = second_reply.expect("fresh completed call") else {
        panic!("expected tool call")
    };
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "fresh");
    assert_eq!(calls[0].args, serde_json::json!({"path":"owned.txt"}));
    let usage = crate::agent::harness::task_usage_delta(before, club.usage_accounting()).unwrap();
    assert_eq!(
        (usage.attempts, usage.input, usage.output),
        (2, Some(18), Some(5))
    );
}

fn provider_recovery_exhausted_status(status: &str, count: usize, usage_expected: bool) {
    let _lock = env_lock();
    let _ordinary = ScopedEnv::set("ANGEL_HTTP_RETRIES", "1");
    let _rate = ScopedEnv::set("ANGEL_HTTP_RATELIMIT_RETRIES", "2");
    let _ordinary_wait = ScopedEnv::set("ANGEL_HTTP_BACKOFF_MS", "0");
    let _rate_wait = ScopedEnv::set("ANGEL_HTTP_RATELIMIT_BACKOFF_MS", "0");
    let _jitter = ScopedEnv::set("ANGEL_HTTP_JITTER", "0");
    let body = if usage_expected {
        r#"{"error":{"code":"1302","message":"Rate limit reached for requests"},"usage":{"prompt_tokens":7,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":4}}}"#
    } else {
        r#"{"error":{"message":"gateway unavailable"}}"#
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nRetry-After: 0\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (base, stop, hits, server) = provider_recovery_server(vec![(response, false); count]);
    let club = HttpClub::new("glm", base, "glm-5.3-flash", None);
    let before = club.usage_accounting();
    let began = std::time::Instant::now();
    let reply = club.chat_streaming(
        &[ChatMsg::user("owned retry exhaustion")],
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    );
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert!(reply.unwrap_err().contains(&status[..3]));
    assert!(began.elapsed() < Duration::from_secs(4));
    assert_eq!(hits.load(Ordering::SeqCst), count);
    let usage = crate::agent::harness::task_usage_delta(before, club.usage_accounting()).unwrap();
    assert_eq!(usage.attempts, count as u64);
    if usage_expected {
        assert_eq!(
            (usage.input, usage.output, usage.cache_read),
            (Some(21), Some(6), Some(12))
        );
    } else {
        assert_eq!(
            (usage.input, usage.output, usage.cache_read),
            (None, None, None)
        );
        assert!(!usage.core_complete);
    }
    assert_eq!(usage.total_prompt, usage_expected.then_some(21));
}

#[test]
fn provider_recovery_glm_rate_limit_exhaustion_is_bounded() {
    provider_recovery_exhausted_status("429 Too Many Requests", 3, true);
}

#[test]
fn provider_recovery_glm_server_failure_exhaustion_keeps_usage_unknown() {
    provider_recovery_exhausted_status("500 Internal Server Error", 2, false);
}

#[test]
fn provider_recovery_explicit_finish_before_keepalives_commits_text_and_tools() {
    let _lock = env_lock();
    let _restore = ProviderRecoveryKnobs;
    resync_stream_knobs_from_env();
    for tool in [false, true] {
        let frame = if tool {
            serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"finished","function":{"name":"read_file","arguments":"{\"path\":\"owned.txt\"}"}}]},"finish_reason":"tool_calls"}]})
        } else {
            serde_json::json!({"choices":[{"delta":{"content":"complete answer"},"finish_reason":"stop"}]})
        };
        let body = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {frame}\n\n"
        );
        let (base, stop, hits, server) = provider_recovery_server(vec![(body, true)]);
        let club = HttpClub::new("glm", base, "glm-5.3-flash", None);
        let (reply, visible) = run_stream(&club, &AtomicBool::new(false));
        stop.store(true, Ordering::SeqCst);
        server.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        match reply.expect("explicit finish reason commits without DONE") {
            ClubReply::Text(text) => {
                assert!(!tool);
                assert_eq!(text, "complete answer");
            }
            ClubReply::Calls(calls) => {
                assert!(tool);
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].id, "finished");
            }
        }
        assert!(!visible.contains("provider stream ended before completion"));
    }
}

#[test]
fn auth_matrix_http_bearer_and_redacted_errors() {
    let _lock = crate::tests::env_lock();
    let secret = "fixture-j-auth-secret12";
    unsafe { std::env::set_var("ANGEL_J_AUTH_SECRET", secret) };
    let cases = [
        (
            "200",
            json_response(r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#),
        ),
        (
            "401",
            http_response(
                "401 Unauthorized",
                r#"{"error":{"message":"bad key fixture-j-auth-secret12"}}"#,
            ),
        ),
        (
            "429",
            http_response(
                "429 Too Many Requests",
                r#"{"error":{"message":"rate fixture-j-auth-secret12"}}"#,
            ),
        ),
        (
            "500",
            http_response(
                "500 Internal Server Error",
                r#"{"error":{"message":"boom fixture-j-auth-secret12"}}"#,
            ),
        ),
        ("malformed", json_response("not-json")),
    ];
    let mut rows = Vec::new();
    for (label, response) in cases {
        let (base, requests, handle) = serve_seq(vec![response]);
        let club = HttpClub::new("auth-matrix", &base, "m", Some(secret.to_string()));
        let result = club.respond("hi");
        let _ = handle.join();
        let captured = requests.lock().unwrap().join("\n");
        assert!(
            captured.contains(&format!("Bearer {secret}")),
            "{label}: Authorization missing secret"
        );
        let err = result.err().unwrap_or_default();
        assert!(
            !err.contains(secret),
            "{label}: secret leaked in error: {err}"
        );
        let identity = crate::agent::harness::run_identity::endpoint_identity(&base);
        assert!(identity.contains("insecure-local"), "{label}: {identity}");
        rows.push(format!("http|{label}|pass|{identity}"));
    }
    let (base, _requests, handle) = serve_seq(vec![json_response("{}")]);
    let https = base.replacen("http://", "https://", 1);
    let club = HttpClub::new("auth-matrix-tls", &https, "m", Some(secret.to_string()));
    let err = club.respond("hi").unwrap_err();
    let _ = handle.join();
    assert!(!err.contains(secret), "tls reject leaked secret: {err}");
    rows.push(format!(
        "https|plain-http-reject|pass|{}",
        crate::agent::harness::run_identity::endpoint_identity(&https)
    ));
    if std::env::var_os("ANGEL_J_WRITE_AUTH_MATRIX").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/audits/evidence/2026-09-08-straight-a/J/auth-matrix.md");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut md =
            String::from("# Auth/TLS matrix\n\nadapter|case|result|identity\n---|---|---|---\n");
        for row in &rows {
            md.push_str(row);
            md.push('\n');
        }
        let _ = std::fs::write(path, md);
    }
}

#[test]
fn d06b_practice_identity_records_opt_in() {
    let _guard = crate::tests::env_lock();
    let opted_in = {
        let _practice = ScopedEnv::set("ANGEL_PRACTICE", "1");
        assert_eq!(PracticeClub::new().live_model_name(), None);
        PracticeClub::new().route_identity().model
    };
    let _practice = ScopedEnv::unset("ANGEL_PRACTICE");
    let fallback = PracticeClub::new().route_identity().model;
    assert_eq!(PracticeClub::new().live_model_name(), None);
    assert_eq!(opted_in.as_deref(), Some("practice (ANGEL_PRACTICE=1)"));
    assert_eq!(fallback.as_deref(), Some("practice"));
}

#[test]
fn sota_moa_configured_remote_extra_participates_and_names_both_seats() {
    let _lock = env_lock();
    let _scrub = scrub_sota_moa_env();
    let _always = ScopedEnv::set("ANGEL_SOTA_MOA_ALWAYS", "1");
    let _strict = ScopedEnv::set("ANGEL_SOTA_MOA_STRICT_ROUTES", "1");
    let _primary = ScopedEnv::set("ANGEL_SOTA_MOA_PROPOSE_CLUB", "glm-5.3-flash");
    let _aggregate = ScopedEnv::set("ANGEL_SOTA_MOA_AGG_CLUB", "glm-5.3-flash");
    let _extras = ScopedEnv::set(
        "ANGEL_SOTA_MOA_EXTRA_PROPOSERS",
        "glm-5.3,glm-5.3-flash,glm-5.3",
    );
    let _research = ScopedEnv::set("ANGEL_SOTA_MOA_GROK_RESEARCH", "0");
    let _width = ScopedEnv::set("ANGEL_SOTA_MOA_WIDTH", "2");
    struct Seat {
        name: &'static str,
        calls: std::sync::atomic::AtomicUsize,
    }
    impl Club for Seat {
        fn label(&self) -> &str {
            self.name
        }
        fn respond(&self, _: &str) -> Result<String, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(format!("A concrete implementation plan from {}", self.name))
        }
    }
    let primary = Arc::new(Seat {
        name: "glm-5.3-flash",
        calls: Default::default(),
    });
    let second = Arc::new(Seat {
        name: "glm-5.3",
        calls: Default::default(),
    });
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = vec![
        (
            primary.name.into(),
            primary.clone(),
            Arc::new(AtomicBool::new(true)),
        ),
        (
            second.name.into(),
            second.clone(),
            Arc::new(AtomicBool::new(true)),
        ),
    ];
    let formation = sota_moa_club(&links).unwrap();
    let mut telemetry = String::new();
    formation
        .chat_streaming(
            &[ChatMsg::user("compare two implementation plans")],
            &[],
            &AtomicBool::new(false),
            &mut |delta| {
                if let StreamDelta::Reasoning(text) = delta {
                    telemetry.push_str(text);
                }
            },
        )
        .unwrap();
    assert_eq!(second.calls.load(Ordering::SeqCst), 1);
    assert_eq!(primary.calls.load(Ordering::SeqCst), 2);
    assert!(telemetry.contains("glm-5.3-flash"), "{telemetry}");
    assert!(
        telemetry.contains("propose glm-5.3-flash,glm-5.3 ·"),
        "{telemetry}"
    );
    println!(
        "G02c remote roster: glm-5.3-flash proposer + aggregate; glm-5.3 proposer; both named in telemetry"
    );
}
#[test]
fn model_choices_collapse_shared_aliases_but_preserve_distinct_connections() {
    let mut bag = Bag::for_render_test(&[
        ("provider", &[("same-model", true)]),
        ("sota", &[("same-model", true)]),
    ]);
    assert_eq!(
        bag.route_choices().len(),
        2,
        "distinct connections remain selectable"
    );
    bag.agents[1].slots[0].club = Arc::clone(&bag.agents[0].slots[0].club);
    assert!(bag.select_route(0, 0));
    let choices = bag.route_choices();
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].agent_index, 0);
    assert!(choices[0].selected);
    assert!(bag.select_route(1, 0));
    let choices = bag.route_choices();
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].agent_index, 1, "keep the active alias selected");
    assert!(choices[0].selected);
    assert_eq!(
        bag.route_choices(),
        choices,
        "cache retains the same visible identity"
    );
}

#[test]
fn openai_api_transport_selection_is_narrow_and_invalid_config_is_visible() {
    for model in [
        "gpt-6.2-sol",
        "gpt-6.2-astra",
        "gpt-6.2-sol-2026-11-17",
        "gpt-6.1-sol",
        "gpt-6.1-terra",
        "gpt-6-astra",
        "gpt-6-sol",
        "gpt-6-luna",
        "gpt-6-astra-2026-09-25",
    ] {
        assert_eq!(
            openai_api_uses_responses("https://api.openai.com/v1", model, None),
            Ok(true)
        );
    }
    for (base, model) in [
        ("http://api.openai.com/v1", "gpt-6-astra"),
        ("https://api.openai.com.evil.invalid/v1", "gpt-6-astra"),
        ("https://gateway.invalid/v1", "gpt-6-astra"),
        ("https://api.openai.com/custom", "gpt-6-astra"),
        ("https://api.openai.com/v1", "custom-gpt-6-astra"),
        ("https://api.openai.com/v1", "gpt-6-astra-custom"),
        ("https://api.openai.com/v1", "gpt-5.6-sol"),
    ] {
        assert_eq!(openai_api_uses_responses(base, model, None), Ok(false));
    }
    assert_eq!(
        openai_api_uses_responses("http://gateway/v1", "custom", Some("responses")),
        Ok(true)
    );
    assert_eq!(
        openai_api_uses_responses("https://api.openai.com/v1", "gpt-6-astra", Some("chat")),
        Ok(false)
    );
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "fixture-key");
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-6-astra");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", "http://127.0.0.1:1/v1");
    let _transport = ScopedEnv::set("ANGEL_OPENAI_API_TRANSPORT", "typo");
    let (_, route, _) = optional_openai_api_http_club().expect("bad config remains visible");
    assert!(
        route.is_available(),
        "API key availability does not need an OAuth login"
    );
    let error = route.chat(&[ChatMsg::user("inspect")], &[]).unwrap_err();
    assert!(error.contains("ANGEL_OPENAI_API_TRANSPORT"), "{error}");
    let _disabled = ScopedEnv::set("ANGEL_API_CLUBS", "none");
    assert!(optional_openai_api_http_club().is_none());
}

#[test]
fn openai_api_responses_preserves_effort_caps_auth_tools_and_formation_accounting() {
    use crate::agent::harness::formation_budget::{Budget, enter};
    use std::io::Write;
    let _guard = env_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let request = read_http_request(&mut socket);
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        writeln!(socket, "data: {}\n", serde_json::json!({"type":"response.output_item.done", "item":{"type":"function_call","id":"fc-test","call_id":"call-test","name":"inspect","arguments":"{}"}})).unwrap();
        writeln!(socket, "data: {}\n", serde_json::json!({"type":"response.completed","response":{"usage":{"input_tokens":10,"output_tokens":3,"input_tokens_details":{"cached_tokens":2}}}})).unwrap();
        request
    });
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "fixture-key");
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-6-astra");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", &format!("http://{addr}/v1"));
    let _transport = ScopedEnv::set("ANGEL_OPENAI_API_TRANSPORT", "responses");
    let _effort = ScopedEnv::set("ANGEL_OPENAI_API_REASONING_EFFORT", "high");
    let _cap = ScopedEnv::set("ANGEL_OPENAI_API_MAX_TOKENS", "8192");
    resync_reasoning_effort_env_from_env();
    resync_max_tokens_env_from_env();
    let (_, route, _) = optional_openai_api_http_club().unwrap();
    assert!(route.supports_formation_budget());
    assert_eq!(route.reasoning_effort().as_deref(), Some("high"));
    assert_eq!(route.env_namespace(), Some("OPENAI_API"));
    assert!(matches!(
        route.route_metadata().output_budget,
        OutputBudgetPolicy::Explicit {
            tokens: 8192,
            source: OutputBudgetSource::PerClubEnv
        }
    ));
    let budget = Budget::new(Some(1), None);
    let _budget = enter(Some(budget.clone()));
    let reply = route
        .chat(
            &[ChatMsg::user("inspect")],
            &[ToolDef {
                name: "inspect".into(),
                description: "inspect fixture".into(),
                params: serde_json::json!({"type":"object","properties":{}}),
            }],
        )
        .unwrap();
    assert!(matches!(reply, ClubReply::Calls(ref calls) if calls[0].name == "inspect"));
    let request = server.join().unwrap();
    let (headers, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("POST /v1/responses "));
    let headers = headers.to_ascii_lowercase();
    assert!(headers.contains("authorization: bearer fixture-key"));
    for name in [
        "chatgpt-account-id",
        "session_id",
        "originator",
        "openai-beta",
    ] {
        assert!(!headers.contains(name));
    }
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["model"], "gpt-6-astra");
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(
        body["max_output_tokens"], 1024,
        "shared allocation fits actual Responses output field"
    );
    assert_eq!(body["tools"][0]["name"], "inspect");
    assert_eq!(body["tools"][0]["strict"], false);
    assert!(body.get("messages").is_none());
    assert!(
        body.get("include").is_none(),
        "custom endpoints do not inherit OAuth selectors"
    );
    let snapshot = budget.snapshot();
    assert_eq!(snapshot["reserved"], 0);
    assert_eq!(snapshot["spent"], 13);
    assert_eq!(snapshot["calls"][0]["requested_output"], 8192);
    assert_eq!(snapshot["calls"][0]["max_output"], 1024);
    assert_eq!(snapshot["calls"][0]["settled"], true);
}

#[test]
fn openai_api_responses_preserves_global_caps_and_rejects_invalid_effort_before_network() {
    let _guard = env_lock();
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "fixture-key");
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-6-astra");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", "http://127.0.0.1:1/v1");
    let _transport = ScopedEnv::set("ANGEL_OPENAI_API_TRANSPORT", "responses");
    let _effort = ScopedEnv::set("ANGEL_OPENAI_API_REASONING_EFFORT", "none");
    let _cap = ScopedEnv::unset("ANGEL_OPENAI_API_MAX_TOKENS");
    let _global = ScopedEnv::set("ANGEL_CLUB_MAX_TOKENS", "512");
    resync_reasoning_effort_env_from_env();
    resync_max_tokens_env_from_env();
    let (_, route, _) = optional_openai_api_http_club().unwrap();
    assert!(matches!(
        route.route_metadata().output_budget,
        OutputBudgetPolicy::Explicit {
            tokens: 512,
            source: OutputBudgetSource::GlobalEnv
        }
    ));
    let error = route.chat(&[ChatMsg::user("inspect")], &[]).unwrap_err();
    assert!(
        error.contains("effort") && error.contains("none"),
        "{error}"
    );
    let _global = ScopedEnv::unset("ANGEL_CLUB_MAX_TOKENS");
    resync_max_tokens_env_from_env();
    assert_eq!(
        route.route_metadata().output_budget,
        OutputBudgetPolicy::ProviderNative
    );
}

#[test]
fn openai_api_responses_settles_failed_cancelled_and_incomplete_attempts() {
    use crate::agent::harness::formation_budget::{Budget, RequestWallScope, enter};
    use std::io::Write;
    let _guard = env_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for scenario in 0..3 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            read_http_request(&mut socket);
            if scenario == 0 {
                socket.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            } else {
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
                writeln!(
                    socket,
                    "data: {}\n",
                    serde_json::json!({"type":"response.output_text.delta","delta":"partial"})
                )
                .unwrap();
                let _ = writeln!(
                    socket,
                    "data: {}\n",
                    serde_json::json!({"type":"response.incomplete","response":{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}})
                );
            }
        }
    });
    let _scope = ScopedEnv::set("ANGEL_API_CLUBS", "openai");
    let _key = ScopedEnv::set("ANGEL_OPENAI_KEY", "fixture-key");
    let _model = ScopedEnv::set("ANGEL_OPENAI_API_MODEL", "gpt-6-astra");
    let _url = ScopedEnv::set("ANGEL_OPENAI_API_URL", &format!("http://{addr}/v1"));
    let _transport = ScopedEnv::set("ANGEL_OPENAI_API_TRANSPORT", "responses");
    let _effort = ScopedEnv::set("ANGEL_OPENAI_API_REASONING_EFFORT", "low");
    let _cap = ScopedEnv::set("ANGEL_OPENAI_API_MAX_TOKENS", "8192");
    resync_reasoning_effort_env_from_env();
    resync_max_tokens_env_from_env();
    let (_, route, _) = optional_openai_api_http_club().unwrap();
    for scenario in 0..3 {
        let budget = Budget::new(Some(1), None);
        let _budget = enter(Some(budget.clone()));
        let cancel = AtomicBool::new(false);
        let result =
            route.chat_streaming(&[ChatMsg::user("inspect")], &[], &cancel, &mut |delta| {
                if scenario == 1 && matches!(delta, StreamDelta::Content(_)) {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        if scenario == 0 {
            assert!(result.is_err());
        }
        if scenario == 2 {
            let ClubReply::Text(text) = result.unwrap() else {
                panic!("partial text")
            };
            assert!(
                text.contains("1024"),
                "actual formation-fitted cap must label truncation: {text}"
            );
            assert!(!text.contains("plan-managed") && !text.contains("8192"));
        }
        let snapshot = budget.snapshot();
        assert_eq!(snapshot["reserved"], 0);
        assert_eq!(snapshot["calls"][0]["settled"], true);
        assert!(
            snapshot["spent"].is_null(),
            "missing provider usage remains unknown"
        );
    }
    server.join().unwrap();
    let budget = Budget::new(Some(100), None);
    let _budget = enter(Some(budget.clone()));
    let _wall = RequestWallScope::enter(std::time::Instant::now());
    let error = route.chat(&[ChatMsg::user("too late")], &[]).unwrap_err();
    assert!(error.contains("deadline"), "{error}");
    assert!(
        budget.snapshot()["calls"].as_array().unwrap().is_empty(),
        "no reservation before an already-expired request"
    );
}

#[test]
fn econ_contract_rides_as_its_route_when_the_request_offers_tools() {
    let ask = [ChatMsg::user("Return only the JSON, nothing else")];
    let route = crate::agent::harness::book::ing_drivers::OUTPUT_CONTRACT.cells();
    assert_eq!(
        crate::agent::club::provision::econ_contract(&ask, true).as_deref(),
        Some(route.as_str())
    );
    assert!(
        crate::agent::club::provision::econ_contract(&ask, false)
            .unwrap()
            .contains("angelX output contract")
    );
    let spliced = [ChatMsg::system(route.as_str()), ask[0].clone()];
    assert!(crate::agent::club::provision::econ_contract(&spliced, true).is_none());
}

#[test]
fn reordered_cheap_generation_cannot_expand_the_native_pool() {
    let _guard = env_lock();
    let _scrub = scrub_sota_moa_env();
    let _unset = ScopedEnv::unset("ANGEL_SOTA_MOA_TEST_UNSET");
    let dir = std::env::temp_dir().join(format!(
        "angel-moa-cheap-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("preferences.json");
    let mut config: serde_json::Value = serde_json::from_str(include_str!("../../../lib/club/moa-preferences.json")).unwrap();
    config["cheap_fallback"].as_array_mut().unwrap().reverse();
    std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    let generation = test_preferences(&path);
    let links: Vec<(String, Arc<dyn Club>, Arc<AtomicBool>)> = [
        ("codex-run", "openai"), ("kimi", "kimi-k3"),
        ("openrouter", "tencent/hy3:free"), ("longcat", "longcat"),
    ].into_iter().map(|(name, model)| (
        name.to_string(), Arc::new(LabelClub(model)) as Arc<dyn Club>, Arc::new(AtomicBool::new(true))
    )).collect();
    let cheap = ordered_cheap_links_for_test(&links, &generation);
    assert_eq!(cheap.iter().map(|(name, _, _)| name.as_str()).collect::<Vec<_>>(), vec!["longcat", "openrouter"]);
    for preferences in [&generation.cheap_propose, &generation.cheap_judge, &generation.cheap_verify, &generation.cheap_aggregate] {
        let selected = pick_sota_role(&cheap, "ANGEL_SOTA_MOA_TEST_UNSET", preferences);
        assert!(matches!(selected.label(), "longcat" | "tencent/hy3:free"));
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn glm_sampling_overrides_apply_only_to_glm_provider_route() {
    let _guard = env_lock();
    let _temp = ScopedEnv::set("ANGEL_GLM_TEMPERATURE", "0.6");
    let _top_p = ScopedEnv::set("ANGEL_GLM_TOP_P", "0.95");

    let glm = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        Some("test-key".to_string()),
    );
    let body = glm
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("GLM body builds");
    assert_eq!(body.get("temperature").and_then(|v| v.as_f64()), Some(0.6));
    assert_eq!(body.get("top_p").and_then(|v| v.as_f64()), Some(0.95));

    let ds = HttpClub::new(
        "deepseek",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        Some("test-key".to_string()),
    );
    let ds_body = ds
        .build_body(&[ChatMsg::user("hi")], &[], true)
        .expect("DeepSeek body builds");
    assert!(ds_body.get("temperature").is_none());
    assert!(ds_body.get("top_p").is_none());
}

#[test]
fn glm_reasoning_repetition_loop_detector_catches_spirals_without_false_positives() {
    // Non-repeating math derivation > 20 KiB must never trigger.
    let mut derivation = String::new();
    for i in 0..320 {
        derivation.push_str(&format!(
            "Step {i}: checking eigenvalue lambda_{i} = {:.6} and residual norm {:.4e} against row {}.\n",
            (i as f64) * 1.37123,
            1e-3 / ((i + 1) as f64),
            i % 30
        ));
    }
    assert!(derivation.len() > 20_000);
    assert!(!http::detect_reasoning_repetition_loop(&derivation));

    // Verbatim repetition spiral > 16 KiB must trigger immediately.
    let mut spiral = "Initial normal thinking before getting stuck.\n".repeat(400);
    let stuck_phrase = "Wait, let me re-verify the sign of row k in the ReLU critical point equation because maybe we flipped the sign. ";
    for _ in 0..20 {
        spiral.push_str(stuck_phrase);
    }
    assert!(spiral.len() > 16_384);
    assert!(http::detect_reasoning_repetition_loop(&spiral));
}

#[test]
fn kimi_k3_replays_reasoning_and_declares_vision_modalities() {
    let kimi = HttpClub::new(
        "kimi-k3",
        "https://api.moonshot.ai/v1",
        "kimi-k3",
        Some("test-key".to_string()),
    )
    .with_env_namespace("KIMI");
    let meta = kimi.route_metadata();
    assert_eq!(meta.input_modalities, vec!["text", "image"]);

    let mut asst = ChatMsg::assistant_calls(vec![ToolCall {
        id: "call_1".into(),
        name: "shell".into(),
        args: serde_json::json!({"command": "ls"}),
    }]);
    asst.private_reasoning = Some(Arc::<str>::from("inspect workspace first"));
    let messages = vec![
        ChatMsg::user("check /app"),
        asst,
        ChatMsg::tool("call_1", "ok"),
    ];
    let tools = vec![ToolDef {
        name: "shell".into(),
        description: "run shell".into(),
        params: serde_json::json!({"type": "object"}),
    }];
    let body = kimi
        .build_body(&messages, &tools, true)
        .expect("Kimi K3 body builds");
    assert_eq!(
        body["messages"][1]["reasoning_content"].as_str(),
        Some("inspect workspace first")
    );
    assert!(
        kimi.reasoning_levels().iter().any(|lvl| lvl == "max"),
        "Kimi K3 must advertise max reasoning effort"
    );
    let or_kimi = HttpClub::new(
        "kimi",
        "https://openrouter.ai/api/v1",
        "moonshotai/kimi-k3",
        Some("test-key".to_string()),
    );
    assert_eq!(or_kimi.route_metadata().input_modalities, vec!["text", "image"]);
    assert!(
        or_kimi.reasoning_levels().iter().any(|lvl| lvl == "max"),
        "OpenRouter Kimi K3 must advertise max reasoning effort"
    );
    let or_body = or_kimi
        .build_body(&messages, &tools, true)
        .expect("OpenRouter Kimi K3 body builds");
    assert_eq!(
        or_body["messages"][1]["reasoning_content"].as_str(),
        Some("inspect workspace first")
    );
}

#[test]
fn meta_muse_supports_max_effort_and_vision_modalities() {
    assert!(discovery::META_REASONING_LEVELS.contains(&"max"));
    for id in [
        "muse-spark-open",
        "meta/muse-spark-open",
        "accounts/fireworks/models/muse-spark-open",
    ] {
        assert_eq!(
            static_model_input_modalities(id),
            Some(&["text", "image"][..]),
            "{id}"
        );
        assert_eq!(static_model_window(id), Some((1_000_000, true)), "{id}");
    }
    assert_eq!(
        static_model_window("muse-spark-1.3-contributor"),
        Some((1_000_000, true))
    );
    let or_muse = HttpClub::new(
        "meta",
        "https://openrouter.ai/api/v1",
        "meta/muse-spark-open",
        Some("test-key".to_string()),
    );
    assert_eq!(or_muse.route_metadata().input_modalities, ["text", "image"]);
    assert!(
        or_muse
            .reasoning_levels()
            .iter()
            .any(|lvl| lvl == "xhigh"),
        "OpenRouter muse-spark-open must advertise xhigh effort"
    );
    assert!(
        or_muse.reasoning_levels().iter().any(|lvl| lvl == "max"),
        "OpenRouter muse-spark-open must advertise max effort"
    );
    let mut asst = ChatMsg::assistant_calls(vec![ToolCall {
        id: "call_m1".into(),
        name: "shell".into(),
        args: serde_json::json!({"command": "ls"}),
    }]);
    asst.private_reasoning = Some(Arc::<str>::from("check files before editing"));
    let messages = vec![
        ChatMsg::user("inspect /app"),
        asst,
        ChatMsg::tool("call_m1", "ok"),
    ];
    let tools = vec![ToolDef {
        name: "shell".into(),
        description: "run shell".into(),
        params: serde_json::json!({"type": "object"}),
    }];
    let body = or_muse
        .build_body(&messages, &tools, true)
        .expect("OpenRouter muse-spark-open body builds");
    assert_eq!(
        body["messages"][1]["reasoning_content"].as_str(),
        Some("check files before editing")
    );
}

#[test]
fn glm_clean_seat_omits_competition_loop_and_caveman_pages() {
    let _guard = env_lock();
    let _clean = ScopedEnv::set("ANGEL_GLM_CLEAN_SEAT", "1");
    let _intro = ScopedEnv::set("ANGEL_BOOK_INTRO", "1");
    let glm = HttpClub::new(
        "glm",
        "https://api.z.ai/api/coding/paas/v4",
        "glm-5.3-flash",
        Some("test-key".to_string()),
    )
    .with_provider_contract(ProviderContract::Glm);
    let tools = vec![ToolDef {
        name: "read_file".into(),
        description: "read".into(),
        params: serde_json::json!({"type": "object"}),
    }];
    let messages = vec![
        ChatMsg::system("⠽⠉⠍⠁"),
        ChatMsg::user("fix bug"),
    ];
    let body = glm
        .build_body(&messages, &tools, true)
        .expect("GLM clean seat body builds");
    let sys = body["messages"][0]["content"].as_str().unwrap_or("");
    assert!(!sys.contains("competition loop"), "competition boilerplate should be stripped: {sys}");
    assert!(!sys.contains("caveman line"), "caveman preamble rule should be stripped: {sys}");
}

#[test]
fn qwen4_effort_ladder_normalization_window_and_reasoning_replay() {
    let _guard = env_lock();
    let _dialect = ScopedEnv::unset("ANGEL_LOCAL_REASONING_DIALECT");
    let _per_club = ScopedEnv::unset("ANGEL_LOCAL_REASONING_EFFORT");
    let _global = ScopedEnv::unset("ANGEL_REASONING_EFFORT");
    let _caveman = ScopedEnv::set("ANGEL_SOTA_CAVEMAN", "0");
    resync_reasoning_effort_env_from_env();

    assert!(is_qwen4_model("qwen4-35b-a3b"));
    assert!(is_qwen4_model("qwen/qwen4-35b-a3b"));
    assert!(is_qwen4_model("radixark/qwen4-35b-a3b-nvfp4"));
    assert!(is_qwen4_model("qwen4"));
    assert!(!is_qwen4_model("qwen3.8-27b"));
    assert!(!is_qwen4_model("qwen3-4b"));
    assert!(!is_qwen4_model("qwen-4b"));
    assert!(!is_qwen4_model("chewwt/dm_qwen4b_emulator"));

    assert_eq!(static_model_window("qwen4-35b-a3b"), Some((1_048_576, true)));
    assert_eq!(folklore_reasoning("qwen4-35b-a3b"), Some(true));
    assert_eq!(
        static_model_input_modalities("qwen4-35b-a3b"),
        Some(&["text", "image"][..])
    );

    let club = HttpClub::new(
        "local",
        "http://192.168.1.144:8004/v1",
        "Qwen4-35B-A3B",
        None,
    );
    assert_eq!(
        club.reasoning_levels()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["none", "low", "high", "xhigh"]
    );
    assert_eq!(club.set_reasoning_effort("medium"), None);
    assert_eq!(club.set_reasoning_effort("minimal"), None);
    assert_eq!(club.set_reasoning_effort("max"), None);
    assert!(club.checked_launch_effort("medium").is_err());
    assert_eq!(
        club.checked_launch_effort("xhigh").as_deref(),
        Ok("xhigh")
    );
    assert_eq!(club.set_reasoning_effort("xhigh").as_deref(), Some("xhigh"));

    for (req, expected) in [
        ("none", "none"),
        ("off", "none"),
        ("low", "low"),
        ("high", "high"),
        ("xhigh", "xhigh"),
    ] {
        let body = club
            .build_body_with_effort(&[ChatMsg::user("hi")], &[], true, Some(req))
            .expect("qwen4 body builds");
        assert_eq!(body["reasoning_effort"], serde_json::json!(expected));
        assert!(body.get("chat_template_kwargs").is_none());
    }

    let mut asst = ChatMsg::assistant_calls(vec![ToolCall {
        id: "call_q4_1".into(),
        name: "read_file".into(),
        args: serde_json::json!({"path": "src/main.rs"}),
    }]);
    asst.private_reasoning = Some(Arc::<str>::from("inspect entry point"));
    let messages = vec![
        ChatMsg::user("check main"),
        asst,
        ChatMsg::tool("call_q4_1", "fn main() {}"),
    ];
    let body = club
        .build_body_with_effort(&messages, &[], true, Some("low"))
        .expect("qwen4 multi-turn body builds");
    assert_eq!(
        body["messages"][1]["reasoning_content"].as_str(),
        Some("inspect entry point")
    );
}

#[test]
fn extract_prose_tool_calls_recovers_qwen4_xml_parameters() {
    let raw = r#"<tool_call>
<function=read_file>
<parameter=path>
src/main.rs
</parameter>
<parameter=start_line>
10
</parameter>
<parameter=show_hidden>
false
</parameter>
</function>
</tool_call>
<tool_call>
<function=write_note>
<parameter=body>
line 1
  line 2
</parameter>
<parameter=tags>
["a", "b"]
</parameter>
</function>
</tool_call>
<tool_call>
<function=list_files>
</function>
</tool_call>"#;
    let calls = extract_prose_tool_calls(raw);
    assert_eq!(calls.len(), 3, "expected 3 calls, got {calls:?}");
    assert_eq!(calls[0].name, "read_file");
    assert_eq!(
        calls[0].args,
        serde_json::json!({"path": "src/main.rs", "start_line": 10, "show_hidden": false})
    );
    assert_eq!(calls[1].name, "write_note");
    assert_eq!(
        calls[1].args,
        serde_json::json!({"body": "line 1\n  line 2", "tags": ["a", "b"]})
    );
    assert_eq!(calls[2].name, "list_files");
    assert_eq!(calls[2].args, serde_json::json!({}));
}
