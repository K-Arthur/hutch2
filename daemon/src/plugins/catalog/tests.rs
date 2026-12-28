use super::*;
use crate::plugins::host::{HostStatus, Reason};

fn registry() -> Json {
    crate::json::parse(
        r#"{"plugins":[{"name":"bluesky","version":"0.4.1","capabilities":["channel"],"provides":"bluesky",
        "url":"https://github.com/zeroclaw-labs/zeroclaw-plugins/releases/download/plugins/bluesky-0.4.1.zip",
        "sha256":"acee4fbbaa6c05584e7bd50691a49f4eab61b2b872eaa3f26f295fed55f0f244"},
        {"name":"bad name","version":"1.0.0","capabilities":["tool"],"url":"https://x.test/a.zip","sha256":"00"},
        {"name":"plain","version":"1.0.0","capabilities":["tool"],"url":"http://x.test/a.zip",
        "sha256":"acee4fbbaa6c05584e7bd50691a49f4eab61b2b872eaa3f26f295fed55f0f244"},
        {"name":"nosum","version":"1.0","capabilities":["tool"],"url":"https://x.test/a.zip","sha256":""}]}"#,
    )
    .unwrap()
}

fn no_host() -> HostStatus {
    HostStatus {
        available: false,
        reason: Some(Reason::BuiltWithoutPlugins),
        version: "0.9.0".to_string(),
        commit: "6c78ba59bce6a3d5079cf0c0310488770e264ad4".to_string(),
    }
}

#[test]
fn bad_entries_are_left_out_with_a_reason() {
    let (entries, issues) = parse(&registry()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "bluesky");
    assert_eq!(issues.len(), 3, "{issues:?}");
    assert!(issues.iter().any(|i| i.contains("not https")));
    assert!(issues.iter().any(|i| i.contains("semantic version")));
}

#[test]
fn nothing_is_installable_without_the_host() {
    let (entries, _) = parse(&registry()).unwrap();
    let view = entry_json(&entries[0], &no_host());
    assert_eq!(view.get("installable").and_then(Json::as_bool), Some(false));
    assert_eq!(
        view.get("blocked_by").and_then(Json::as_str),
        Some("plugin_host_unavailable")
    );
    assert_eq!(view.get("trust").and_then(Json::as_str), Some("unverified"));
}

#[test]
fn a_registry_must_be_https() {
    let error = browse("http://example.test/registry.json", &no_host()).unwrap_err();
    assert!(error.contains("https"), "{error}");
}
