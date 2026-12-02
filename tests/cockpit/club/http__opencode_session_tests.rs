use super::opencode_session;

#[test]
fn opencode_zen_and_go_share_one_stable_session() {
    let go = opencode_session("https://opencode.ai/zen/go/v1").expect("go session");
    let zen = opencode_session("https://opencode.ai/zen/v1").expect("zen session");
    assert!(!go.is_empty());
    assert_eq!(go, zen);
    assert_eq!(opencode_session("https://opencode.ai/zen/go/v1"), Some(go));
}

#[test]
fn other_endpoints_send_no_session_header() {
    assert!(opencode_session("https://api.openai.com/v1").is_none());
    assert!(opencode_session("https://api.deepseek.com").is_none());
    assert!(opencode_session("http://127.0.0.1:8011/v1").is_none());
}
