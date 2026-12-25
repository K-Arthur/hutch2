#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;

use hutch_daemon::json::{self, Json};
use hutch_daemon::mcp::{self, InstallOptions, McpRegistry};

use support::TestDir;

const PRESET_IDS: [&str; 9] = [
    "ffmpeg-skill",
    "makemyclip-editor",
    "mcp-video-analyzer",
    "yutu",
    "ig-mcp",
    "tiktok-agent-publisher",
    "mcp-image",
    "minimax-mcp",
    "local-dry-run",
];

fn daemon_bin() -> String {
    std::env::var("CARGO_BIN_EXE_hutch-daemon")
        .or_else(|_| std::env::var("CARGO_BIN_EXE_hutch_daemon"))
        .expect("daemon binary env")
}

fn default_server_for(id: &str) -> String {
    mcp::find_preset(id)
        .map(|preset| preset.default_server.to_string())
        .expect("preset")
}

#[test]
fn presets_list_contains_curated_servers_and_local_fallback() {
    let presets = mcp::presets_json();
    let items = presets.as_array().expect("preset array");
    let ids: Vec<&str> = items
        .iter()
        .filter_map(|item| item.get("id").and_then(Json::as_str))
        .collect();
    for required in PRESET_IDS {
        assert!(
            ids.contains(&required),
            "missing preset {required}: {ids:?}"
        );
    }
    let local = items
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some("local-dry-run"))
        .expect("local preset");
    assert_eq!(
        local.get("requires_auth").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        local.get("category").and_then(Json::as_str),
        Some("builtin")
    );
}

fn assert_installed_config(id: &str, config: &mcp::McpServerConfig) {
    let text = config.to_json().to_string();
    assert!(text.contains("\"launch\":\"on_demand\""));
    assert!(
        !text.contains("api_key") && !text.contains("Bearer "),
        "{text}"
    );
    if id == "local-dry-run" {
        assert!(config.env_refs.is_empty());
        assert!(config.credential_refs().is_empty());
        assert_eq!(config.class_for("export_bundle").as_str(), "write");
        assert_eq!(config.class_for("dry_run_publish").as_str(), "send");
        assert_eq!(
            config.tier_for("dry_run_publish").map(|tier| tier.as_str()),
            Some("require_approval_external_publish")
        );
    }
    for (tool, class) in &config.tool_classes {
        if *class == hutch_policy::ActionClass::Send {
            assert_eq!(
                config.tier_for(tool).map(|tier| tier.as_str()),
                Some("require_approval_external_publish"),
                "{id}: publish tool {tool} must require approval"
            );
        }
    }
    if id == "ffmpeg-skill" {
        assert_eq!(config.allowlist.len(), 12, "core 12 allowlist");
    }
    if id == "minimax-mcp" {
        assert!(config.content.audio);
    }
}

#[test]
fn installing_every_preset_writes_valid_sanitized_configs() {
    let dir = TestDir::new("mcp-presets");
    let app_data = dir.app_data();
    for id in PRESET_IDS {
        let options = InstallOptions {
            command_override: (id == "local-dry-run").then(daemon_bin),
            ..InstallOptions::default()
        };
        let installed = mcp::install_preset(&app_data, id, &options).expect("install preset");
        assert_eq!(installed.get("preset").and_then(Json::as_str), Some(id));
        let server = default_server_for(id);
        let config = mcp::load_server(&app_data, &server)
            .expect("load")
            .expect("installed config");
        assert_installed_config(id, &config);
    }
    let local = default_server_for("local-dry-run");
    let duplicate = mcp::install_preset(&app_data, "local-dry-run", &InstallOptions::default());
    assert!(
        duplicate
            .expect_err("duplicate refused")
            .contains("already exists")
    );
    let forced = mcp::install_preset(
        &app_data,
        "local-dry-run",
        &InstallOptions {
            force: true,
            command_override: Some(daemon_bin()),
            ..InstallOptions::default()
        },
    );
    assert!(forced.is_ok());
    let raw = std::fs::read_to_string(mcp::server_path(&app_data, &local)).expect("read");
    assert!(raw.contains("\"mcp-local\""));
}

fn local_registry(app_data: &std::path::Path, workspace: &std::path::Path) -> McpRegistry {
    let installed = mcp::install_preset(
        app_data,
        "local-dry-run",
        &InstallOptions {
            force: true,
            command_override: Some(daemon_bin()),
            ..InstallOptions::default()
        },
    )
    .expect("install local preset");
    assert_eq!(
        installed.get("server").and_then(Json::as_str),
        Some("local-dry-run")
    );
    McpRegistry::for_app(app_data, Some(workspace))
}

fn assert_local_export(registry: &McpRegistry, workspace: &std::path::Path) {
    let export = registry
        .call_tool_raw(
            "local-dry-run",
            "export_bundle",
            Json::object(vec![
                ("platform", Json::string("tiktok")),
                ("title", Json::string("Build in public")),
                ("caption", Json::string("short caption")),
                ("video_path", Json::string("draft.mp4")),
                ("path", Json::string("tiktok-bundle.json")),
            ]),
        )
        .expect("export bundle");
    let bundle_path = workspace.join(".hutch/exports/tiktok-bundle.json");
    assert!(bundle_path.is_file(), "{}", export.text);
    let bundle = json::parse(&std::fs::read_to_string(&bundle_path).expect("read")).expect("json");
    assert_eq!(
        bundle.get("status").and_then(Json::as_str),
        Some("exported")
    );
    assert_eq!(
        bundle.get("platform").and_then(Json::as_str),
        Some("tiktok")
    );
    assert_eq!(bundle.get("dry_run").and_then(Json::as_bool), Some(true));
}

fn assert_local_dry_run(registry: &McpRegistry) {
    let dry = registry
        .call_tool_raw(
            "local-dry-run",
            "dry_run_publish",
            Json::object(vec![
                ("platform", Json::string("tiktok")),
                ("title", Json::string("Build in public")),
            ]),
        )
        .expect("dry run");
    assert!(!dry.is_error);
    let receipt = json::parse(&dry.text).expect("receipt json");
    assert_eq!(
        receipt.get("status").and_then(Json::as_str),
        Some("dry_run")
    );
    assert_eq!(
        receipt.get("published").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(receipt.get("network").and_then(Json::as_bool), Some(false));
    assert!(
        receipt
            .get("receipt_id")
            .and_then(Json::as_str)
            .is_some_and(|id| id.starts_with("dryrun-"))
    );
}

#[test]
fn builtin_local_dry_run_serves_export_bundle_and_dry_run_without_auth() {
    let dir = TestDir::new("mcp-local-dry");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let registry = local_registry(&app_data, &workspace);
    assert_local_export(&registry, &workspace);
    assert_local_dry_run(&registry);
    registry.shutdown();
}

#[test]
fn cli_installs_presets_and_runs_builtin_dry_run_server_command() {
    let dir = TestDir::new("mcp-cli");
    let app_data = dir.app_data();
    let output = std::process::Command::new(daemon_bin())
        .args([
            "mcp",
            "install",
            "--preset",
            "local-dry-run",
            "--app-data",
            app_data.to_str().expect("path"),
        ])
        .output()
        .expect("run cli install");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let installed = json::parse(&String::from_utf8_lossy(&output.stdout)).expect("json");
    assert_eq!(
        installed.get("preset").and_then(Json::as_str),
        Some("local-dry-run")
    );
    let path = mcp::server_path(&app_data, "local-dry-run");
    assert!(path.is_file());
    let server = mcp::load_server(&app_data, "local-dry-run")
        .expect("load")
        .expect("config");
    assert_eq!(server.command, daemon_bin());
    let config = mcp::server_path(&app_data, "local-dry-run");
    let status = std::process::Command::new(daemon_bin())
        .args([
            "mcp",
            "status",
            "--app-data",
            app_data.to_str().expect("path"),
        ])
        .output()
        .expect("status");
    assert!(status.status.success());
    let view = json::parse(&String::from_utf8_lossy(&status.stdout)).expect("json");
    let array = view.as_array().expect("array");
    assert_eq!(array.len(), 1);
    assert_eq!(array[0].get("running").and_then(Json::as_bool), Some(false));
    assert!(config.is_file());
    let _: PathBuf = path;
}
