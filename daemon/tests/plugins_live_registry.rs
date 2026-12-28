//! Acceptance: list ZeroClaw's own plugin registry over https. Needs the
//! network, so it is ignored by default:
//! `cargo test -p hutch-daemon --test plugins_live_registry -- --ignored`.

use hutch_daemon::json::Json;
use hutch_daemon::plugins::catalog;
use hutch_daemon::plugins::host::{HostStatus, Reason};

const REGISTRY: &str =
    "https://raw.githubusercontent.com/zeroclaw-labs/zeroclaw-plugins/main/registry.json";

#[test]
#[ignore]
fn zeroclaw_registry_lists_with_nothing_installable() {
    let host = HostStatus {
        available: false,
        reason: Some(Reason::BuiltWithoutPlugins),
        version: "0.9.0".to_string(),
        commit: "6c78ba59bce6a3d5079cf0c0310488770e264ad4".to_string(),
    };
    let view = catalog::browse(REGISTRY, &host).expect("registry");
    let plugins = view.get("plugins").and_then(Json::as_array).unwrap();
    assert!(!plugins.is_empty(), "{view}");
    for plugin in plugins {
        assert_eq!(
            plugin.get("installable").and_then(Json::as_bool),
            Some(false)
        );
        assert_eq!(
            plugin.get("trust").and_then(Json::as_str),
            Some("unverified")
        );
        let needs = plugin.get("needs").unwrap().to_string();
        assert!(needs.contains("install"), "{plugin}");
    }
    let names: Vec<&str> = plugins
        .iter()
        .filter_map(|p| p.get("name").and_then(Json::as_str))
        .collect();
    eprintln!(
        "{} entries, issues {}",
        plugins.len(),
        view.get("issues").unwrap()
    );
    eprintln!("{names:?}");
}
