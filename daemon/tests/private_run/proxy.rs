use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::private::{PrivateRuns, PrivateStart};
use hutch_daemon::provider::http::{HttpRequest, HttpTransport};
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::routing::PinnedRoute;
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{SystemHttp, write_provider_record, write_router_config};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use crate::provider::{
    MemoryCredentials, MockRequest, MockResponse, MockServer, default_rules, model,
    provider_record, router_config,
};
use crate::support::{TestDir, write_policy};

struct Fixture {
    _dir: TestDir,
    app_data: PathBuf,
    store: Arc<Store>,
    run_id: String,
    pinned: PinnedRoute,
    server: MockServer,
}

fn mock_server() -> MockServer {
    MockServer::start(Arc::new(|_request| {
        MockResponse::json(
            json::parse(
                r#"{"id":"gen-1","model":"cloud-model","choices":[{"message":{"role":"assistant","content":"ASSISTANT-SECRET"}}],"usage":{"prompt_tokens":2,"completion_tokens":1,"total_tokens":3}}"#,
            )
            .expect("response json"),
        )
    }))
}

fn write_config(app_data: &std::path::Path, server: &MockServer, workspace: &std::path::Path) {
    write_policy(app_data, workspace, 60);
    std::fs::create_dir_all(app_data.join("memory/bots")).expect("memory dir");
    std::fs::write(app_data.join("memory/about-you.md"), "ABOUT-YOU-SECRET").expect("about you");
    std::fs::write(app_data.join("memory/bots/default.md"), "BOT-MEMORY-SECRET")
        .expect("bot memory");
    let provider = provider_record(
        "proxy",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        "env:PRIVATE_PROXY_KEY",
        vec![model(
            "cloud-model",
            Tier::Balanced,
            8000,
            0.000001,
            0.000002,
            &[],
            &[],
        )],
    );
    write_provider_record(app_data, &provider).expect("provider");
    write_router_config(
        app_data,
        &router_config(&["proxy"], default_rules(), Default::default()),
    )
    .expect("router");
}

fn setup(name: &str) -> Fixture {
    let server = mock_server();
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    write_config(&app_data, &server, &dir.path().join("workspace"));
    let store = Arc::new(Store::open(paths::transcript_path(&app_data)).expect("transcript store"));
    let private = PrivateRuns::new();
    let run_id = private.mint_run_id();
    let pinned = PinnedRoute {
        provider_id: "proxy".to_string(),
        model_id: "cloud-model".to_string(),
    };
    private.begin(
        &run_id,
        Some("sess-1".to_string()),
        "default",
        "PROMPT-SECRET",
        &PrivateStart {
            pinned: pinned.clone(),
            provider_name: "proxy".to_string(),
            local: false,
        },
    );
    Fixture {
        _dir: dir,
        app_data,
        store,
        run_id,
        pinned,
        server,
    }
}

fn call(fixture: &Fixture) -> (String, Vec<MockRequest>) {
    let credentials =
        Arc::new(MemoryCredentials::new().with("env:PRIVATE_PROXY_KEY", "proxy-secret"));
    let attribution = Arc::new(ProxyAttribution::new());
    attribution.set_private(&fixture.run_id, "default", fixture.pinned.clone());
    let proxy = ProxyServer::start(
        fixture.app_data.clone(),
        Arc::clone(&fixture.store),
        Arc::new(SystemHttp),
        credentials,
        Arc::clone(&attribution),
        None,
    )
    .expect("proxy server");
    let body = json::parse(
        r#"{"model":"ignored","messages":[{"role":"system","content":"SYSTEM-PREFIX"},{"role":"user","content":"PROMPT-SECRET"}],"stream":false}"#,
    )
    .expect("request body");
    let request = HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/chat/completions", proxy.base_url()),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            (
                "Authorization".to_string(),
                format!(
                    "Bearer {}",
                    attribution
                        .mint(hutch_daemon::provider::proxy::Principal::Agent(
                            "default".to_string()
                        ))
                        .expect("proxy token")
                ),
            ),
        ],
        body: Some(body.to_string()),
    };
    let response = SystemHttp.send(&request).expect("private proxied call");
    assert_eq!(response.status, 200, "{}", response.body);
    (response.body, fixture.server.requests())
}

fn assert_cost_only(store: &Store, run_id: &str) {
    let records = store.records().expect("records");
    assert_eq!(records.len(), 1, "{records:?}");
    let record = &records[0];
    assert_eq!(record.get("run_id").and_then(Json::as_str), Some(run_id));
    assert_eq!(
        record.get("type").and_then(Json::as_str),
        Some("budget.tick")
    );
    let payload = record.get("payload").expect("payload");
    assert_eq!(
        payload.get("bot_id").and_then(Json::as_str),
        Some("default")
    );
    assert!(payload.get("prompt").is_none());
    assert!(payload.get("content").is_none());
    assert_eq!(
        payload.get("run_total_usd").and_then(Json::as_f64),
        Some(0.000004)
    );
    assert_eq!(
        payload.get("session_total_usd").and_then(Json::as_f64),
        Some(0.000004)
    );
    let cost = payload.get("cost").expect("cost");
    assert_eq!(
        cost.get("computed_usd").and_then(Json::as_f64),
        Some(0.000004)
    );
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
    let rollups = store.rollups().expect("rollups");
    let bot = rollups
        .bots
        .iter()
        .find(|rollup| rollup.scope_id == "default")
        .expect("bot rollup");
    assert_eq!(bot.total.spent_usd(), Some(0.000004));
}

fn assert_upstream(requests: &[MockRequest]) {
    assert_eq!(requests.len(), 1);
    let upstream = &requests[0].body;
    assert!(upstream.contains("SYSTEM-PREFIX"), "{upstream}");
    assert!(upstream.contains("PROMPT-SECRET"), "{upstream}");
    assert!(!upstream.contains("ABOUT-YOU-SECRET"), "{upstream}");
    assert!(!upstream.contains("BOT-MEMORY-SECRET"), "{upstream}");
}

#[test]
fn a_private_proxied_call_writes_one_cost_tick_and_no_routing_or_cache_record() {
    let fixture = setup("private-proxy");
    let (body, requests) = call(&fixture);
    assert!(body.contains("ASSISTANT-SECRET"), "{body}");
    assert_cost_only(&fixture.store, &fixture.run_id);
    assert_upstream(&requests);
}
