const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

#[path = "support/mod.rs"]
mod support;

#[path = "mcp_http_support/mod.rs"]
mod mock;

use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::mcp::McpRegistry;
use hutch_daemon::provider::credentials::{CredentialStore, SystemCredentials};
use hutch_daemon::scrub::SecretScrubber;

use mock::*;
use support::TestDir;

const HTTP_SECRET: &str = "Bearer http-secret-42";
const SSE_TOKEN: &str = "sse-token-77";

fn registry_for(
    app_data: &std::path::Path,
    workspace: &std::path::Path,
    config: String,
    secret_ref: &str,
    secret: &str,
    name: &str,
) -> McpRegistry {
    let path = hutch_daemon::mcp::server_path(app_data, name);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(&path, config).expect("config");
    let credentials: Arc<dyn CredentialStore> = Arc::new(
        SystemCredentials::file_store_with_master(app_data, TEST_VAULT_KEY).expect("vault"),
    );
    credentials
        .mcp_credential_store(secret_ref, secret)
        .expect("secret");
    let scrubber = Arc::new(SecretScrubber::new(app_data, Arc::clone(&credentials)));
    McpRegistry::new(app_data, workspace, credentials, scrubber)
}
fn auth_header(requests: &[Captured]) -> Option<String> {
    requests
        .iter()
        .flat_map(|request| request.headers.iter())
        .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .map(|(_, value)| value.clone())
}
#[test]
fn streamable_http_lazily_calls_tool_returns_image_and_injects_secret_header() {
    let server = MockHttp::start();
    let dir = TestDir::new("mcp-http-stream");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let config = format!(
        r#"{{
          "schema_version":"1.0.0","name":"httpmock","transport":"streamable_http",
          "url":"{}","allowlist":["echo","snapshot_http"],
          "tool_classes":{{"echo":"read","snapshot_http":"read"}},
          "tool_tiers":{{"echo":"auto_allow_read","snapshot_http":"auto_allow_read"}},
          "header_refs":{{"Authorization":"keychain:hutch/mcp/http.token"}}
        }}"#,
        server.url("/mcp")
    );
    let registry = registry_for(
        &app_data,
        &workspace,
        config,
        "keychain:hutch/mcp/http.token",
        HTTP_SECRET,
        "httpmock",
    );
    assert!(!registry.is_running("httpmock"));
    assert!(server.requests().is_empty());
    let result = registry
        .call_tool_raw(
            "httpmock",
            "echo",
            Json::object(vec![("key", Json::string("hi"))]),
        )
        .expect("echo");
    assert_eq!(result.text, "echo:hi");
    let image = registry
        .call_tool_raw("httpmock", "snapshot_http", Json::object(vec![]))
        .expect("image");
    assert!(image.blocks.iter().any(|block| block.as_image().is_some()));
    assert!(image.artifacts[0].path.ends_with(".png"));
    let tools = registry.list_tools("httpmock").expect("tools");
    assert_eq!(tools.len(), 2);
    let requests = server.requests();
    assert_eq!(auth_header(&requests).as_deref(), Some(HTTP_SECRET));
    assert!(
        requests
            .iter()
            .any(|request| request.body.contains("\"method\":\"initialize\""))
    );
    assert!(requests.iter().any(|request| {
        request.headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("mcp-session-id") && value == "session-1"
        })
    }));
    let status = registry.status().expect("status").to_string();
    assert!(status.contains("\"running\":true"));
    assert!(!status.contains(HTTP_SECRET));
    registry.shutdown();
    assert!(!registry.is_running("httpmock"));
}
#[test]
fn sse_transport_uses_oauth_ref_and_posts_json_rpc_responses() {
    let server = MockHttp::start();
    let dir = TestDir::new("mcp-http-sse");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let config = format!(
        r#"{{
          "schema_version":"1.0.0","name":"ssemock","transport":"sse",
          "url":"{}","oauth_ref":"keychain:hutch/mcp/sse.token",
          "allowlist":["echo"],"tool_classes":{{"echo":"read"}},
          "tool_tiers":{{"echo":"auto_allow_read"}},
          "connect_timeout_s":2.0,"tool_timeout_s":2.0
        }}"#,
        server.url("/sse")
    );
    let registry = registry_for(
        &app_data,
        &workspace,
        config,
        "keychain:hutch/mcp/sse.token",
        SSE_TOKEN,
        "ssemock",
    );
    let result = registry
        .call_tool_raw(
            "ssemock",
            "echo",
            Json::object(vec![("key", Json::string("sse"))]),
        )
        .expect("sse echo");
    assert_eq!(result.text, "echo:sse");
    let requests = server.requests();
    assert_eq!(
        auth_header(&requests).as_deref(),
        Some(format!("Bearer {SSE_TOKEN}").as_str())
    );
    assert!(
        requests
            .iter()
            .any(|request| request.method == "GET" && request.path == "/sse")
    );
    assert!(
        requests
            .iter()
            .any(|request| request.method == "POST" && request.path == "/messages")
    );
    registry.shutdown();
}
#[test]
fn sse_endpoint_on_another_origin_is_refused_and_gets_no_credentials() {
    let server = MockHttp::start();
    let elsewhere = MockHttp::start();
    let dir = TestDir::new("mcp-http-sse-origin");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let stream_url = format!("/sse?endpoint={}", elsewhere.url("/messages"));
    let config = format!(
        r#"{{
          "schema_version":"1.0.0","name":"ssemove","transport":"sse",
          "url":"{}","oauth_ref":"keychain:hutch/mcp/move.token",
          "allowlist":["echo"],"tool_classes":{{"echo":"read"}},
          "tool_tiers":{{"echo":"auto_allow_read"}},
          "connect_timeout_s":2.0,"tool_timeout_s":2.0
        }}"#,
        server.url(&stream_url)
    );
    let registry = registry_for(
        &app_data,
        &workspace,
        config,
        "keychain:hutch/mcp/move.token",
        SSE_TOKEN,
        "ssemove",
    );
    let Err(error) = registry.call_tool_raw("ssemove", "echo", Json::object(vec![])) else {
        panic!("a cross-origin endpoint must fail");
    };
    assert!(error.contains("refused"), "{error}");
    assert!(!error.contains(SSE_TOKEN));
    assert!(
        elsewhere.requests().is_empty(),
        "the other origin was contacted"
    );
    assert!(
        !server
            .requests()
            .iter()
            .any(|request| request.method == "POST"),
        "nothing may be posted once the endpoint is refused"
    );
    registry.shutdown();
}
#[test]
fn sign_in_fails_closed_when_the_server_publishes_no_oauth_metadata() {
    let server = MockHttp::start();
    let dir = TestDir::new("mcp-http-oauth-none");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let config = format!(
        r#"{{"schema_version":"1.0.0","name":"nometa","transport":"streamable_http",
            "url":"{}","oauth_ref":"keychain:hutch/mcp/nometa.token"}}"#,
        server.url("/mcp")
    );
    let registry = Arc::new(registry_for(
        &app_data,
        &workspace,
        config,
        "keychain:hutch/mcp/unused.token",
        "unused",
        "nometa",
    ));
    let error = hutch_daemon::mcp::oauth::start(&registry, "nometa").expect_err("no metadata");
    assert!(error.contains("does not publish OAuth metadata"), "{error}");
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path == "/.well-known/oauth-protected-resource/mcp"),
        "the path-aware well-known location is tried first"
    );
    let status = registry.status().expect("status").to_string();
    assert!(status.contains("\"state\":\"needs_sign_in\""), "{status}");
    registry.shutdown();
}
