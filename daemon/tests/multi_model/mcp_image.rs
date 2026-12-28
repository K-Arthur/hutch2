use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::mcp::{McpClient, McpServerConfig};
use hutch_daemon::provider::multimodal::{ContentBlock, ToolResultMessage};
use hutch_daemon::provider::{Difficulty, ProviderKind, RunRequest, Tier};

use crate::helpers::*;
use crate::provider_support::*;

fn fixture_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/multi_model/fixtures/mcp_image_server.py")
}

fn config() -> McpServerConfig {
    McpServerConfig {
        name: "image-fixture".to_string(),
        transport: "stdio".to_string(),
        command: "python3".to_string(),
        args: vec![fixture_script().display().to_string()],
        env: BTreeMap::new(),
        cwd: None,
        allowlist: vec![
            "snapshot".to_string(),
            "notice".to_string(),
            "broken".to_string(),
        ],
        tool_classes: BTreeMap::new(),
        prices: BTreeMap::new(),
        url: None,
        source: None,
        version: None,
        sha256: None,
        description: None,
        license: None,
        preset: None,
        launch: "on_demand".to_string(),
        idle_timeout_s: 120.0,
        connect_timeout_s: 10.0,
        tool_timeout_s: 30.0,
        max_output_bytes: 1024 * 1024,
        content: hutch_daemon::mcp::ContentPolicy::default(),
        env_refs: BTreeMap::new(),
        header_refs: BTreeMap::new(),
        oauth_ref: None,
        permission_tier: None,
        tool_tiers: BTreeMap::new(),
        oauth_client_id: None,
        allow_remote: false,
        allow_private_network: false,
    }
}

fn mcp_snapshot() -> hutch_daemon::mcp::McpCallResult {
    let mut client = McpClient::spawn(&config()).expect("spawn mcp fixture");
    client.initialize().expect("initialize");
    let result = client
        .call_tool("snapshot", Json::object(vec![]))
        .expect("snapshot");
    client.close();
    result
}

fn run_vision_request(outputs: Vec<ContentBlock>) -> Json {
    let dir = TestDir::new("mm-mcp-vision");
    let server = MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("m");
        MockResponse::json(chat_completion_reply("gen-mcp", model, "QC OK"))
    }));
    let model = model_with(
        "deepseek/deepseek-v4.1-flash-1214",
        Tier::Balanced,
        8_192,
        &["tools", "vision", "reasoning"],
        &["openrouter_tools"],
        &["text", "image"],
    );
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![model],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let mut request = RunRequest::new("review the contact sheet");
    request.difficulty = Difficulty::Standard;
    request.tool_results = vec![ToolResultMessage::new(
        "mcp-call-1",
        Some("snapshot"),
        outputs,
    )];
    router.run_task(request).expect("vision request");
    server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("upstream request")
        .json()
}

#[test]
fn mcp_image_content_flows_into_a_vision_model_request() {
    let result = mcp_snapshot();
    assert!(!result.is_error);
    let image = result
        .blocks
        .iter()
        .find_map(ContentBlock::as_image)
        .expect("image block");
    assert_eq!(image.mime, "image/png");
    assert_eq!((image.width, image.height), (32, 18));
    assert!(image.artifact_id.starts_with("sha256:"));
    assert!(result.text.contains("contact sheet attached"));
    assert!(result.text.contains("[image artifact_id=sha256:"));
    let body = run_vision_request(result.blocks);
    assert!(
        body.to_string().contains("data:image/png;base64,"),
        "MCP image was not passed through natively"
    );
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let tool_message = messages
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) == Some("tool"))
        .expect("tool message");
    assert!(tool_message.to_string().contains("\"type\":\"image_url\""));
}

#[test]
fn mcp_unknown_content_is_reported_and_invalid_images_fail_closed() {
    let mut client = McpClient::spawn(&config()).expect("spawn mcp fixture");
    client.initialize().expect("initialize");
    let notice = client
        .call_tool("notice", Json::object(vec![]))
        .expect("notice result");
    assert!(
        notice.text.contains("audio artifact not saved"),
        "audio content is normalized to an artifact reference: {}",
        notice.text
    );
    assert!(notice.blocks.iter().any(|block| {
        block
            .as_text()
            .is_some_and(|text| text.contains("audio artifact"))
    }));
    let error = match client.call_tool("broken", Json::object(vec![])) {
        Ok(_) => panic!("svg image must be rejected"),
        Err(error) => error,
    };
    client.close();
    assert!(error.starts_with("image_unsupported"), "{error}");
}
