//! Plugin routes on an engine without ZeroClaw's plugin host: the host check
//! says so, every step that needs the host answers 409
//! `plugin_host_unavailable`, a registry must be named and https, and the
//! trust list takes only well-formed public keys.

#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};

fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, Json) {
    let (status, text) = harness::call(port, method, path, None, body);
    (status, json::parse(&text).unwrap_or(Json::Null))
}

#[test]
fn without_a_plugin_host_nothing_installs() {
    let h = harness::Harness::new("plugins", "shell", &Json::object(vec![]), "echo hi", 60);
    let port = h.port;

    let (status, host) = call(port, "GET", "/v1/plugins/host", "");
    assert_eq!(status, 200, "{host}");
    assert_eq!(host.get("available").and_then(Json::as_bool), Some(false));
    assert!(
        host.get("reason").and_then(Json::as_str).is_some(),
        "{host}"
    );
    assert_eq!(
        host.get("required_feature").and_then(Json::as_str),
        Some("plugins-wasm-cranelift")
    );

    for (method, path) in [
        ("GET", "/v1/plugins"),
        ("POST", "/v1/plugins/install"),
        ("POST", "/v1/plugins/bluesky/verify"),
        ("POST", "/v1/plugins/bluesky/update"),
        ("DELETE", "/v1/plugins/bluesky"),
    ] {
        let (status, refused) = call(port, method, path, "{}");
        assert_eq!(status, 409, "{method} {path}: {refused}");
        assert_eq!(
            refused.get("code").and_then(Json::as_str),
            Some("plugin_host_unavailable"),
            "{method} {path}"
        );
    }

    sources_and_trust(port);

    let (status, _) = call(port, "POST", "/v1/plugins/catalog", "{}");
    assert_eq!(status, 400);
    let plain = r#"{"registry":"http://93.184.216.34/registry.json"}"#;
    let (status, refused) = call(port, "POST", "/v1/plugins/catalog", plain);
    assert_eq!(status, 502, "{refused}");
    assert!(refused.to_string().contains("https"), "{refused}");
}

fn sources_and_trust(port: u16) {
    let (status, sources) = call(port, "GET", "/v1/extensions/sources", "");
    assert_eq!(status, 200, "{sources}");
    let on: Vec<&str> = sources
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s.get("default_on").and_then(Json::as_bool) == Some(true))
        .filter_map(|s| s.get("id").and_then(Json::as_str))
        .collect();
    assert_eq!(on, ["hutch"]);

    let (status, keys) = call(port, "GET", "/v1/plugins/trust", "");
    assert_eq!((status, keys.to_string()), (200, "[]".to_string()));
    let key = "ab".repeat(32);
    let add = format!(r#"{{"publisher_key":"{key}","label":"test key"}}"#);
    let (status, keys) = call(port, "POST", "/v1/plugins/trust", &add);
    assert_eq!(status, 200, "{keys}");
    assert!(keys.to_string().contains(&key));
    let (status, _) = call(
        port,
        "POST",
        "/v1/plugins/trust",
        r#"{"publisher_key":"nope"}"#,
    );
    assert_eq!(status, 400);
    let (status, keys) = call(port, "DELETE", &format!("/v1/plugins/trust/{key}"), "");
    assert_eq!((status, keys.to_string()), (200, "[]".to_string()));
}
