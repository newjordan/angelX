use super::connect_text;

#[test]
fn routes_provider_guidance_without_secret_values() {
    let grok = connect_text(Some("GROK"));
    assert!(grok.contains("grok login --oauth"));
    assert!(grok.contains("ANGEL_GROK_OAUTH_FILE"));
    assert!(!grok.contains("oauth-token"));
    assert!(!grok.contains("sk-"));

    let unknown = connect_text(Some("made-up"));
    assert!(unknown.contains("unknown provider"));
    assert!(unknown.contains("usage: /connect"));
    assert!(connect_text(None).contains("providers:"));
    let daybreak = connect_text(Some("DAYBREAK"));
    assert!(daybreak.contains("ANGEL_DAYBREAK_MODEL"));
    assert!(daybreak.contains("ANGEL_DAYBREAK_REASONING_EFFORT"));
    assert!(daybreak.contains("same startup catalog"));
    assert!(daybreak.contains("does not grant or bypass"));
    assert!(connect_text(None).contains("daybreak"));
    let anthropic = connect_text(Some("anthropic"));
    assert!(anthropic.contains("ANTHROPIC_API_KEY"));
    assert!(anthropic.contains("claude-opus-5-5"));
}

#[test]
fn connect_claude_is_the_anthropic_guidance() {
    let text = connect_text(Some("anthropic"));
    for needle in ["ANTHROPIC_API_KEY", "claude-opus-5-5", "claude-sonnet-5-5"] {
        assert!(text.contains(needle), "{needle}");
    }
    assert_eq!(connect_text(Some("claude")), text);
}

#[test]
fn connect_gemini_covers_carbon_hydrogen_and_neon() {
    let text = connect_text(Some("gemini"));
    for needle in [
        "GEMINI_API_KEY",
        "gemini-4-carbon",
        "gemini-4-hydrogen",
        "gemini-4-neon",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    assert_eq!(connect_text(Some("carbon")), text);
    assert_eq!(connect_text(Some("hydrogen")), text);
    assert_eq!(connect_text(Some("neon")), text);
    assert!(connect_text(None).contains("gemini"));
}
