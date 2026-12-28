//! A local MCP server must not inherit the daemon's environment, which can
//! hold provider keys; it gets the small passed-through set, its config's
//! literals and its `env_refs`, nothing else.

#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::mcp::McpRegistry;
use hutch_daemon::provider::credentials::{CredentialStore, SystemCredentials};
use hutch_daemon::scrub::SecretScrubber;
use support::TestDir;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_server.py")
}

#[test]
fn a_local_server_starts_with_a_cleared_environment() {
    let dir = TestDir::new("mcp-stdio-env");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let log = dir.path().join("fixture.log");
    let path = hutch_daemon::mcp::server_path(&app_data, "envcheck");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mcp dir");
    let config = format!(
        r#"{{"schema_version":"1.0.0","name":"envcheck","transport":"stdio",
            "command":"python3","args":["{}"],
            "env":{{"FIXTURE_LOG":"{}"}},
            "env_refs":{{"FIXTURE_TOKEN":"keychain:hutch/mcp/envcheck.token"}},
            "allowlist":["lookup"],"tool_classes":{{"lookup":"read"}}}}"#,
        fixture().display(),
        log.display()
    );
    std::fs::write(&path, config).expect("config");
    let credentials: Arc<dyn CredentialStore> = Arc::new(SystemCredentials::file_store(&app_data));
    credentials
        .mcp_credential_store("keychain:hutch/mcp/envcheck.token", "tok-123")
        .expect("secret");
    let scrubber = Arc::new(SecretScrubber::new(&app_data, Arc::clone(&credentials)));
    let registry = McpRegistry::new(&app_data, &workspace, credentials, scrubber);
    registry.list_tools("envcheck").expect("tools");
    registry.shutdown();
    let text = std::fs::read_to_string(&log).expect("fixture log");
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("env "))
        .expect("env line");
    let names: Vec<&str> = line.split(',').collect();
    for expected in ["FIXTURE_LOG", "FIXTURE_TOKEN", "HUTCH_WORKSPACE", "PATH"] {
        assert!(names.contains(&expected), "{expected} missing from {line}");
    }
    let allowed = hutch_daemon::mcp::stdio_env::PASSED;
    let strays: Vec<&&str> = names
        .iter()
        .filter(|name| {
            !allowed.contains(name)
                && !matches!(**name, "FIXTURE_LOG" | "FIXTURE_TOKEN" | "HUTCH_WORKSPACE")
        })
        .collect();
    // Python and the C library may add a few of their own at start.
    let tolerated = ["LC_CTYPE", "PWD", "SHLVL", "_", "__CF_USER_TEXT_ENCODING"];
    let strays: Vec<&&&str> = strays.iter().filter(|n| !tolerated.contains(n)).collect();
    assert!(strays.is_empty(), "inherited variables leaked: {strays:?}");
}
