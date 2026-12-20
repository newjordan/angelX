use super::*;

#[test]
fn never_panics_on_hostile_reset_headers() {
    for v in [
        "inf",
        "-inf",
        "nan",
        "1e400",
        "1e309",
        "1e30",
        "99999999999999999999999999999",
        "1e400s",
        "999999999999999999999999999999s",
    ] {
        let _ = parse_reset_duration(v);
    }
    assert!(parse_reset_duration("inf").is_none());
    assert!(parse_reset_duration("1e400").is_none());
    assert_eq!(parse_reset_duration("6"), Some(Duration::from_secs(6)));
    assert_eq!(parse_reset_duration("1m30s"), Some(Duration::from_secs(90)));
}

#[test]
fn oversized_reset_year_uses_default_delay() {
    let headers = parse_rate_limit_headers(|key| match key {
        "anthropic-ratelimit-requests-remaining" => Some("0".into()),
        "anthropic-ratelimit-requests-reset" => Some("1000000000000-01-01T00:00:00Z".into()),
        _ => None,
    });
    assert_eq!(headers, Some((0, Duration::from_secs(1))));
}
