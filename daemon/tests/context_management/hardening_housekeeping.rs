use std::sync::Arc;
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::Json;
use hutch_daemon::provider::housekeeping;
use hutch_daemon::provider::http::HttpRequest;
use hutch_daemon::provider::{HttpTransport, Router, RunRequest, SystemHttp, load_config};
use hutch_daemon::supervisor::Supervisor;

use crate::hardening::context_records;
use crate::harness::*;
use crate::support;

const SUMMARY: &str = "Goal: ship context management\nProgress: layer one implemented\nRemaining work: add layer two\nOpen approvals: approval-1 pending\nCritical files: daemon/src/provider/context/mod.rs\nFailing tests: context_management::long_run";

#[test]
fn every_outbound_request_carries_an_explicit_output_ceiling() {
    let fixture = fixture("ctx-hardening-ceilings", 200, None, SUMMARY);
    fixture.attribution.set("run-ceilings", "default");
    seed_run(&fixture.store, "run-ceilings");
    let (status, response) = post_proxy(&fixture, &body_with(long_history(8, 5_000)));
    assert_eq!(status, 200, "{response}");
    let router = Router::new(
        fixture.app_data.clone(),
        Arc::clone(&fixture.store),
        Arc::new(SystemHttp),
        fixture.credentials.clone(),
    );
    router
        .run_task(RunRequest::new("direct ceiling check"))
        .expect("direct run");
    let requests = fixture.server.requests();
    assert!(requests.len() >= 3);
    for request in requests {
        let body = request.json();
        let ceiling = body
            .get("max_tokens")
            .and_then(Json::as_u64)
            .expect("explicit max_tokens");
        assert!(ceiling > 0 && ceiling <= 1000, "bad ceiling {ceiling}");
    }
}

#[test]
fn housekeeping_pin_configuration_is_refused_with_the_reason_named() {
    let fixture = fixture("ctx-hardening-pin", 200, None, SUMMARY);
    let path = fixture.app_data.join("router.json");
    let text = std::fs::read_to_string(&path).expect("router");
    let trimmed = text.trim_end();
    let injected = format!(
        "{},\"housekeeping\":{{\"condenser\":{{\"provider\":\"test\",\"model\":\"cheap-model\"}}}}}}",
        &trimmed[..trimmed.len() - 1]
    );
    std::fs::write(&path, injected).expect("write router");
    let error = load_config(&fixture.app_data).expect_err("must refuse pinned housekeeping");
    assert!(error.contains("housekeeping.condenser"), "{error}");
    assert!(
        error.contains("independently of the run's budget policy"),
        "{error}"
    );
}

fn read_housekeeping_routes(fixture: &Fixture) -> Json {
    let binary = support::write_fake(fixture._dir.path(), "acp", support::STREAM_ACP);
    let pin = support::pin_for(&binary, "0.9.2", "ctx-hardening");
    let settings = support::config(
        fixture.app_data.clone(),
        Some(binary),
        pin,
        Duration::from_secs(2),
    );
    let mut supervisor = Supervisor::new(settings).expect("supervisor");
    supervisor.start().expect("start");
    let channel = Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: "ctx-routes-token-0123456789".to_string(),
            provider: "test".to_string(),
            model: "fake".to_string(),
        },
    )
    .expect("channel");
    let port = channel.port();
    let request = HttpRequest {
        method: "GET".to_string(),
        url: format!("http://127.0.0.1:{port}/v1/housekeeping/routes"),
        headers: vec![(
            "Authorization".to_string(),
            "Bearer ctx-routes-token-0123456789".to_string(),
        )],
        body: None,
    };
    let response = SystemHttp.send(&request).expect("GET housekeeping routes");
    channel.shutdown();
    channel.wait();
    assert_eq!(response.status, 200, "{}", response.body);
    hutch_daemon::json::parse(&response.body).expect("routes json")
}

#[test]
fn housekeeping_route_summary_matches_the_route_the_run_used() {
    let fixture = fixture("ctx-hardening-routes", 200, None, SUMMARY);
    fixture.attribution.set("run-routes", "default");
    seed_run(&fixture.store, "run-routes");
    let (status, response) = post_proxy(&fixture, &body_with(long_history(8, 5_000)));
    assert_eq!(status, 200, "{response}");
    let view = read_housekeeping_routes(&fixture);
    assert_eq!(view.get("available").and_then(Json::as_bool), Some(true));
    assert_eq!(
        view.get("selection").and_then(Json::as_str),
        Some(housekeeping::SELECTION_RULE)
    );
    let budget = view.get("budget").expect("budget");
    assert_eq!(budget.get("per_run_usd").and_then(Json::as_f64), Some(0.5));
    assert_eq!(
        budget.get("shared_with_run").and_then(Json::as_bool),
        Some(true)
    );
    let routes = view.get("routes").and_then(Json::as_array).expect("routes");
    let condenser = routes
        .iter()
        .find(|route| route.get("step").and_then(Json::as_str) == Some("condenser"))
        .expect("condenser route");
    assert_eq!(
        condenser.get("provider").and_then(Json::as_str),
        Some("test")
    );
    assert_eq!(
        condenser.get("model").and_then(Json::as_str),
        Some("cheap-model")
    );
    assert_eq!(condenser.get("tier").and_then(Json::as_str), Some("cheap"));
    let events = context_records(&fixture.store);
    let model = events
        .iter()
        .find_map(|record| {
            let raw = record.get("payload")?;
            (raw.get("event").and_then(Json::as_str) == Some("context.condense"))
                .then(|| raw.get("model_used").cloned())
                .flatten()
        })
        .expect("condense model_used");
    assert_eq!(model.get("provider"), condenser.get("provider"));
    assert_eq!(model.get("model"), condenser.get("model"));
}
