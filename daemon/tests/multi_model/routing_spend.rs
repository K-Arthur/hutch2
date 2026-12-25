use std::path::PathBuf;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ProviderKind, RunRequest, Tier};
use hutch_daemon::store::Store;

use crate::helpers::*;
use crate::provider_support::*;

fn capped_provider(url: &str) -> hutch_daemon::provider::ProviderRecord {
    let mut provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        url,
        vec![model_with(
            "vendor/costly",
            Tier::Balanced,
            8_192,
            &["tools"],
            &["openrouter_tools"],
            &["text"],
        )],
    );
    provider.routing.max_price.prompt = Some(10.0);
    provider.routing.max_price.completion = Some(10.0);
    provider.routing.max_price.request = Some(100.0);
    provider
}

fn capped_server() -> MockServer {
    MockServer::start(Arc::new(|request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.000001, 0.000002, 0.0000005));
        }
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("m");
        MockResponse::json(chat_body(
            "gen-cap",
            model,
            Some("Relace"),
            "OK",
            100,
            10,
            0,
            Some(0.0005),
        ))
    }))
}

struct CappedFixture {
    dir: TestDir,
    server: MockServer,
    router: hutch_daemon::provider::Router,
    store: Arc<Store>,
    workspace: PathBuf,
    credentials: Arc<MemoryCredentials>,
}

fn capped_fixture(name: &str) -> CappedFixture {
    let dir = TestDir::new(name);
    let server = capped_server();
    let provider = capped_provider(server.url());
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let workspace = dir.app_data().join("workspace");
    write_policy(&dir.app_data(), &workspace, r#"{"per_run_usd": 0.0001}"#);
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials.clone());
    CappedFixture {
        dir,
        server,
        router,
        store,
        workspace,
        credentials,
    }
}

fn budgeted_request() -> RunRequest {
    let mut request = RunRequest::new("budgeted run");
    request.difficulty = Difficulty::Standard;
    request
}

#[test]
fn spend_cap_clamps_route_and_provider_max_price() {
    let fixture = capped_fixture("mm-spend-cap");
    let request = budgeted_request();
    let decision = fixture.router.route(&request).expect("route");
    let cap = decision.routing.max_price.request.expect("request cap");
    assert!(cap <= 0.0001 + 1e-12, "cap {cap}");
    fixture.router.run_task(request).expect("run");
    let first = fixture
        .server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request")
        .json();
    let provider_cap = first
        .get("provider")
        .and_then(|value| value.get("max_price"))
        .and_then(|value| value.get("request"))
        .and_then(Json::as_f64)
        .expect("provider max_price.request");
    assert!(
        provider_cap <= 0.0001 + 1e-12,
        "provider cap {provider_cap}"
    );
}

#[test]
fn exhausted_day_cap_zeroes_outbound_route_ceiling() {
    let fixture = capped_fixture("mm-day-cap");
    let request = budgeted_request();
    fixture.router.run_task(request.clone()).expect("first run");
    write_policy(
        &fixture.dir.app_data(),
        &fixture.workspace,
        r#"{"per_day_usd": 0.00005}"#,
    );
    let router = make_router(&fixture.dir.app_data(), fixture.store, fixture.credentials);
    let decision = router.route(&request).expect("second route");
    assert_eq!(decision.routing.max_price.request, Some(0.0));
    assert_eq!(decision.routing.max_price.prompt, Some(0.0));
    assert_eq!(decision.routing.max_price.completion, Some(0.0));
}
