//! Acceptance: ZeroClaw's official v0.9.0 release binary as the plugin host.
//! Needs that binary and the network, so it is ignored by default:
//! `HUTCH_ZEROCLAW_BIN=/path/to/zeroclaw cargo test -p hutch-daemon --test
//! plugins_live_host -- --ignored`. The binary must match the release pin.

use std::path::PathBuf;

use hutch_daemon::json::Json;
use hutch_daemon::plugins::{catalog, host, ops, policy};
use hutch_daemon::supervisor::{Pin, release};

const REGISTRY: &str =
    "https://raw.githubusercontent.com/zeroclaw-labs/zeroclaw-plugins/main/registry.json";

fn registry_entry(status: &host::HostStatus, name: &str) -> Json {
    let view = catalog::browse(REGISTRY, status).unwrap();
    let plugins = view.get("plugins").and_then(Json::as_array).unwrap();
    let found = plugins
        .iter()
        .find(|p| p.get("name").and_then(Json::as_str) == Some(name));
    found.cloned().expect("the package is in the registry")
}

#[test]
#[ignore]
fn the_release_binary_hosts_plugins_and_refuses_unsigned_ones() {
    let binary = PathBuf::from(std::env::var("HUTCH_ZEROCLAW_BIN").expect("HUTCH_ZEROCLAW_BIN"));
    let pin = Pin::release(release::host_asset().expect("release for this target"));
    let app = std::env::temp_dir().join(format!("hutch-live-host-{}", std::process::id()));
    let config_dir = app.join("zeroclaw");
    std::fs::create_dir_all(&config_dir).unwrap();
    let config = format!("schema_version = 4\n{}", policy::zeroclaw_section(&[]));
    std::fs::write(config_dir.join("config.toml"), config).unwrap();

    let status = host::probe(&binary, &pin, &config_dir);
    assert!(status.available, "{:?}", status.reason);

    let engine = ops::Engine {
        binary,
        config_dir: config_dir.clone(),
    };
    assert_eq!(ops::list(&engine, &app).unwrap().to_string(), "[]");

    let entry = registry_entry(&status, "bluesky");
    assert_eq!(entry.get("installable").and_then(Json::as_bool), Some(true));
    let text = |key: &str| entry.get(key).and_then(Json::as_str).unwrap().to_string();
    let (version, digest) = (text("version"), text("digest"));
    let request = ops::InstallRequest {
        registry: REGISTRY,
        name: "bluesky",
        version: &version,
        digest: &digest,
    };
    let refused = ops::install(&engine, &app, &request).unwrap_err();
    assert_eq!(refused.code, "plugin_refused", "{refused:?}");
    assert!(refused.message.contains("unsigned"), "{refused:?}");
    eprintln!("refused as expected: {}", refused.message);

    let wrong = ops::InstallRequest {
        digest: "0",
        ..request
    };
    assert_eq!(
        ops::install(&engine, &app, &wrong).unwrap_err().code,
        "digest_mismatch"
    );
    assert_eq!(
        ops::remove(&engine, &app, "bluesky").unwrap_err().status,
        404
    );

    std::fs::write(config_dir.join("config.toml"), "schema_version = 4\n").unwrap();
    assert_eq!(
        ops::list(&engine, &app).unwrap_err().code,
        "plugin_config_not_ready"
    );
    let _ = std::fs::remove_dir_all(&app);
}
