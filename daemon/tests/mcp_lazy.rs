const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

#[path = "support/mod.rs"]
mod support;

#[path = "mcp_lazy_support/mod.rs"]
mod common;
use common::{SECRET, SECRET_REF, server_config};
use hutch_daemon::json::Json;
use hutch_daemon::mcp::{McpRegistry, content::McpCallResult};
use hutch_daemon::provider::credentials::{CredentialStore, SystemCredentials};
use hutch_daemon::provider::multimodal::ContentBlock;
use hutch_daemon::scrub::SecretScrubber;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::TestDir;
struct LazyEnv {
    dir: TestDir,
    app_data: PathBuf,
    workspace: PathBuf,
    log: PathBuf,
    registry: Arc<McpRegistry>,
}
impl LazyEnv {
    fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let log = dir.path().join("fixture.log");
        let path = hutch_daemon::mcp::server_path(&app_data, "media");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mcp dir");
        std::fs::write(&path, server_config(&log)).expect("config");
        let credentials: Arc<dyn CredentialStore> = Arc::new(
            SystemCredentials::file_store_with_master(&app_data, TEST_VAULT_KEY).expect("vault"),
        );
        credentials
            .mcp_credential_store(SECRET_REF, SECRET)
            .expect("store secret");
        let scrubber = Arc::new(SecretScrubber::new(&app_data, Arc::clone(&credentials)));
        let registry = Arc::new(McpRegistry::new(
            app_data.clone(),
            workspace.clone(),
            Arc::clone(&credentials),
            scrubber,
        ));
        Self {
            dir,
            app_data,
            workspace,
            log,
            registry,
        }
    }
    fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
    fn wait_for_log(&self, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.log_text().contains(needle) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
    fn started_pids(&self) -> Vec<u32> {
        self.log_text()
            .lines()
            .filter_map(|line| line.strip_prefix("started "))
            .filter_map(|value| value.trim().parse().ok())
            .collect()
    }
}
fn image_of(result: &McpCallResult) -> &hutch_daemon::provider::image::ImageBlock {
    result
        .blocks
        .iter()
        .find_map(ContentBlock::as_image)
        .expect("image block")
}
fn assert_artifacts(env: &LazyEnv) {
    let result = env
        .registry
        .call_tool_raw("media", "snapshot", Json::object(vec![]))
        .expect("snapshot");
    assert!(!result.is_error);
    assert!(result.text.contains("frame attached"));
    assert!(result.text.contains("[image artifact_id=sha256:"));
    assert!(result.text.contains(".hutch/artifacts/mcp/media/"));
    let image = image_of(&result);
    assert_eq!(image.mime, "image/png");
    assert_eq!((image.width, image.height), (24, 12));
    assert_eq!(result.artifacts.len(), 1);
    let saved = PathBuf::from(&result.artifacts[0].path);
    assert!(saved.starts_with(&env.workspace));
    assert!(saved.is_file());
    assert!(saved.to_string_lossy().ends_with(".png"));
    let audio = env
        .registry
        .call_tool_raw("media", "audio_clip", Json::object(vec![]))
        .expect("audio");
    assert!(audio.text.contains("audio artifact"));
    assert!(audio.artifacts[0].path.ends_with(".wav"));
    assert!(Path::new(&audio.artifacts[0].path).is_file());
    let blob = env
        .registry
        .call_tool_raw("media", "resource_blob", Json::object(vec![]))
        .expect("resource");
    assert!(blob.text.contains("resource artifact"));
    assert!(Path::new(&blob.artifacts[0].path).is_file());
    let reuse = env
        .registry
        .call_tool_raw("media", "snapshot", Json::object(vec![]))
        .expect("snapshot again");
    assert!(reuse.blocks.iter().any(|block| block.as_image().is_some()));
    assert_eq!(env.started_pids().len(), 1, "one lazy process reused");
    let first = env.registry.list_tools("media").expect("tools list");
    let second = env.registry.list_tools("media").expect("tools list cached");
    assert_eq!(first.len(), second.len());
    assert_eq!(
        env.log_text().matches("tools_list").count(),
        1,
        "tool schemas are cached"
    );
}
fn assert_secret_redaction(env: &LazyEnv) {
    let config = hutch_daemon::mcp::load_server(&env.app_data, "media")
        .expect("load")
        .expect("config");
    assert!(!config.to_json().to_string().contains(SECRET));
    assert!(
        !std::fs::read_to_string(hutch_daemon::mcp::server_path(&env.app_data, "media"))
            .expect("raw config")
            .contains(SECRET)
    );
    env.registry
        .call_tool_raw("media", "leak", Json::object(vec![]))
        .expect("leak call");
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut logs = String::new();
    while Instant::now() < deadline {
        logs = env.registry.server_logs("media").expect("logs").to_string();
        if logs.contains("leaked-secret=") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(logs.contains("[redacted]"), "{logs}");
    assert!(
        !logs.contains(SECRET),
        "secret leaked into MCP logs: {logs}"
    );
    assert!(logs.contains("leaked-secret="), "{logs}");
}
fn assert_reaped(env: &LazyEnv, pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && env.registry.is_running("media") {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !env.registry.is_running("media"),
        "idle server was not reaped"
    );
    assert!(env.wait_for_log(&format!("stopped {pid}"), Duration::from_secs(1)));
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "process {pid} survived reap"
    );
    let status = env.registry.status().expect("status").to_string();
    assert!(status.contains("\"running\":false"));
    assert!(status.contains("\"tools_cached\":5"));
}

#[test]
fn lazy_spawn_artifacts_redaction_idle_reap_and_shutdown_cleanup() {
    let env = LazyEnv::new("mcp-lazy");
    assert!(!env.registry.is_running("media"));
    assert!(!env.log.exists(), "no MCP process starts before first use");
    assert_artifacts(&env);
    assert_secret_redaction(&env);
    let pid = env.started_pids()[0];
    assert!(Path::new(&format!("/proc/{pid}")).exists());
    assert_reaped(&env, pid);

    env.registry
        .call_tool_raw("media", "snapshot", Json::object(vec![]))
        .expect("respawn after reap");
    let pids = env.started_pids();
    assert_eq!(pids.len(), 2, "server starts lazily again after reap");
    let second = pids[1];
    env.registry.shutdown();
    assert!(!env.registry.is_running("media"));
    assert!(env.wait_for_log(&format!("stopped {second}"), Duration::from_secs(1)));
    assert!(!Path::new(&format!("/proc/{second}")).exists());
    drop(env.dir);
}
