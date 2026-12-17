#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hutch_daemon::json::Json;
use hutch_daemon::provider::directory;
use hutch_daemon::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use hutch_daemon::provider::{Difficulty, ProviderKind, Router, RunRequest, Tier};
use hutch_daemon::store::{RunDetail, Store};

use support::*;

const SHEET_WITH_WRITE: &str = r#"{
  "anthropic": {"models": {
    "claude-cheap": {
      "tool_call": true,
      "release_date": "2026-09-01",
      "limit": {"context": 200000, "output": 64000},
      "cost": {"input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75}
    }
  }}
}"#;

const SHEET_WITHOUT_WRITE: &str = r#"{
  "anthropic": {"models": {
    "claude-cheap": {
      "tool_call": true,
      "release_date": "2026-09-01",
      "limit": {"context": 200000, "output": 64000},
      "cost": {"input": 3, "output": 15, "cache_read": 0.3}
    }
  }}
}"#;

const ANTHROPIC_RESPONSE: &str = r#"{
  "id": "msg-cache-write-1",
  "model": "claude-cheap",
  "content": [{"type": "text", "text": "PONG"}],
  "usage": {
    "input_tokens": 200,
    "output_tokens": 10,
    "cache_read_input_tokens": 1500,
    "cache_creation_input_tokens": 300
  }
}"#;

struct FakeAnthropic {
    sheet: String,
    requests: Mutex<Vec<HttpRequest>>,
}

impl HttpTransport for FakeAnthropic {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests
            .lock()
            .expect("requests")
            .push(request.clone());
        if request.url == directory::RATE_SHEET_URL {
            return Ok(HttpResponse {
                status: 200,
                body: self.sheet.clone(),
            });
        }
        if request.url.ends_with("/messages") {
            return Ok(HttpResponse {
                status: 200,
                body: ANTHROPIC_RESPONSE.to_string(),
            });
        }
        Err(format!("unexpected request to {}", request.url))
    }
}

fn anthropic_setup(dir: &TestDir, sheet: &str) -> (Router, Arc<Store>, Arc<FakeAnthropic>) {
    let mut model = model(
        "claude-cheap",
        Tier::Cheap,
        200_000,
        0.000003,
        0.000015,
        &[],
        &["none"],
    );
    model.pricing.cache_read_per_token = Some(0.0000003);
    model.caching.supported = true;
    model.caching.modes = vec!["explicit".to_string()];
    let provider = provider_record(
        "anthropic",
        ProviderKind::Anthropic,
        "http://127.0.0.1:9/v1",
        "env:ANTHROPIC_TEST",
        vec![model],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["anthropic"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let transport = Arc::new(FakeAnthropic {
        sheet: sheet.to_string(),
        requests: Mutex::new(Vec::new()),
    });
    let credentials = Arc::new(MemoryCredentials::new().with("env:ANTHROPIC_TEST", "anth-secret"));
    let router = Router::new(
        dir.app_data(),
        Arc::clone(&store),
        Arc::clone(&transport) as Arc<dyn HttpTransport>,
        credentials,
    );
    (router, store, transport)
}

fn request() -> RunRequest {
    let mut request = RunRequest::new("Summarise the note.");
    request.difficulty = Difficulty::Trivial;
    request.system = "SYS".to_string();
    request
}

fn detail_for(store: &Store, outcome: &Json) -> RunDetail {
    let run_id = outcome
        .get("run_id")
        .and_then(Json::as_str)
        .expect("run id");
    store.run(run_id).expect("detail").expect("run detail")
}

fn cost_record(detail: &RunDetail) -> &Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("cost"))
        .expect("cost record")
}

fn cache_record(detail: &RunDetail) -> &Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("cache.measurement"))
        .and_then(|event| event.get("payload"))
        .expect("cache measurement")
}

fn write_record(detail: &RunDetail) -> &Json {
    detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:router")
                && record.get("reason").and_then(Json::as_str) == Some("cache write measurement")
        })
        .and_then(|record| record.get("raw"))
        .expect("cache write measurement record")
}

#[test]
fn anthropic_cache_writes_are_measured_and_priced_from_the_live_rate_sheet() {
    let dir = TestDir::new("cache-write-priced");
    let (router, store, transport) = anthropic_setup(&dir, SHEET_WITH_WRITE);
    let outcome = router.run_task(request()).expect("run").to_json();
    let detail = detail_for(&store, &outcome);
    let cost = cost_record(&detail);
    let cache = cache_record(&detail);
    let write = write_record(&detail);
    assert_priced_cost(cost, cache);
    assert_write_record(cost, write);
    let computed = cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("computed");
    assert_reconciles(cost, write, computed);
    let sheet_requests = transport
        .requests
        .lock()
        .expect("requests")
        .iter()
        .filter(|request| request.url == directory::RATE_SHEET_URL)
        .count();
    assert_eq!(sheet_requests, 1);
    assert_no_secret_in_requests(&transport);
}

fn assert_priced_cost(cost: &Json, cache: &Json) {
    assert_eq!(cost.get("input_tokens").and_then(Json::as_u64), Some(2000));
    assert_eq!(
        cost.get("cached_input_tokens").and_then(Json::as_u64),
        Some(1500)
    );
    assert_eq!(cost.get("total_tokens").and_then(Json::as_u64), Some(2010));
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
    let computed = cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("computed");
    assert!((computed - 0.002325).abs() < 1e-12, "{computed}");
    assert_eq!(
        cache.get("cache_read_tokens").and_then(Json::as_u64),
        Some(1500)
    );
}

fn assert_write_record(cost: &Json, write: &Json) {
    assert_eq!(
        write.get("event").and_then(Json::as_str),
        Some("cache.write.measurement")
    );
    assert_eq!(
        write.get("cost_id").and_then(Json::as_str),
        cost.get("cost_id").and_then(Json::as_str)
    );
    assert_eq!(
        write.get("cache_write_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        write.get("cache_write_tokens").and_then(Json::as_u64),
        Some(300)
    );
    assert_eq!(
        write.get("cache_write_field").and_then(Json::as_str),
        Some("usage.cache_creation_input_tokens")
    );
    let rate = write
        .get("cache_write_rate_per_token")
        .and_then(Json::as_f64)
        .expect("write rate");
    assert!((rate - 0.00000375).abs() < 1e-15, "{rate}");
    assert_eq!(
        write
            .get("unpriced_cache_write_tokens")
            .and_then(Json::as_u64),
        Some(0)
    );
    let write_cost = write
        .get("cache_write_cost_usd")
        .and_then(Json::as_f64)
        .expect("write cost");
    assert!((write_cost - 0.001125).abs() < 1e-12, "{write_cost}");
}

fn assert_reconciles(cost: &Json, write: &Json, computed: f64) {
    let prices = cost.get("unit_prices").expect("unit prices");
    let prompt = prices.get("prompt").and_then(Json::as_f64).expect("prompt");
    let completion = prices
        .get("completion")
        .and_then(Json::as_f64)
        .expect("completion");
    let cache_read = prices
        .get("cache_read")
        .and_then(Json::as_f64)
        .expect("cache read");
    let input = cost.get("input_tokens").and_then(Json::as_u64).unwrap();
    let cached = cost
        .get("cached_input_tokens")
        .and_then(Json::as_u64)
        .unwrap();
    let output = cost.get("output_tokens").and_then(Json::as_u64).unwrap();
    let writes = write
        .get("cache_write_tokens")
        .and_then(Json::as_u64)
        .unwrap();
    let write_rate = write
        .get("cache_write_rate_per_token")
        .and_then(Json::as_f64)
        .unwrap();
    let uncached = input - cached - writes;
    let expected = (uncached as f64) * prompt
        + (cached as f64) * cache_read
        + (writes as f64) * write_rate
        + (output as f64) * completion;
    assert!(
        (expected - computed).abs() < 1e-12,
        "expected {expected} vs {computed}"
    );
}

fn assert_no_secret_in_requests(transport: &Arc<FakeAnthropic>) {
    let requests = transport.requests.lock().expect("requests");
    for request in requests
        .iter()
        .filter(|request| request.url == directory::RATE_SHEET_URL)
    {
        for (_, value) in &request.headers {
            assert!(!value.contains("anth-secret"));
        }
    }
}

#[test]
fn missing_live_cache_write_rate_leaves_the_cost_unknown_not_understated() {
    let dir = TestDir::new("cache-write-unpriced");
    let (router, store, _transport) = anthropic_setup(&dir, SHEET_WITHOUT_WRITE);
    let outcome = router.run_task(request()).expect("run").to_json();
    let detail = detail_for(&store, &outcome);
    let cost = cost_record(&detail);
    let write = write_record(&detail);

    assert_eq!(cost.get("computed_usd"), Some(&Json::Null));
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        cost.get("unpriced_tokens").and_then(Json::as_u64),
        Some(2010)
    );
    assert_eq!(
        write.get("cache_write_tokens").and_then(Json::as_u64),
        Some(300)
    );
    assert_eq!(write.get("cache_write_rate_per_token"), Some(&Json::Null));
    assert_eq!(
        write
            .get("unpriced_cache_write_tokens")
            .and_then(Json::as_u64),
        Some(300)
    );
}
