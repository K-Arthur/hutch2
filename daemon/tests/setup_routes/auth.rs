use crate::harness::{Harness, TOKEN};

#[test]
fn setup_routes_require_the_channel_token() {
    let harness = Harness::new("setup-auth");
    for (method, path, body) in [
        ("GET", "/v1/setup", ""),
        ("POST", "/v1/setup/workspace", r#"{"path":"/tmp"}"#),
        (
            "POST",
            "/v1/setup/provider/key",
            r#"{"provider":"openrouter","key":"sk-test"}"#,
        ),
        (
            "POST",
            "/v1/setup/provider/local",
            r#"{"provider":"ollama"}"#,
        ),
        ("POST", "/v1/setup/bot", r#"{"name":"Miles"}"#),
    ] {
        let (status, _) = harness.call(method, path, None, body);
        assert_eq!(status, 401, "{method} {path} was not token-gated");
    }
    let (status, _) = harness.call("GET", "/v1/setup", Some(TOKEN), "");
    assert_eq!(status, 200);
}
