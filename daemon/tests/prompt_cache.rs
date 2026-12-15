#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ModelMetadata, Router, RunRequest, Tier};
use hutch_daemon::store::{RunDetail, Store, stored_input_cost_usd};

use support::*;

const PROMPT_RATE: f64 = 0.00000002;
const COMPLETION_RATE: f64 = 0.0000005;
const CACHE_RATE: f64 = 0.000000015;
const MIN_CACHE_PREFIX_BYTES: usize = 4096;

fn cached_model(id: &str, mode: Option<&str>) -> ModelMetadata {
    let mut value = model(
        id,
        Tier::Cheap,
        100_000,
        0.0000001,
        0.000001,
        &[],
        &["none"],
    );
    if let Some(mode) = mode {
        value.caching.supported = true;
        value.caching.modes = vec![mode.to_string()];
    }
    value
}

fn layered_request(
    run_id: &str,
    prepared_at: &str,
    system: &str,
    memory: &str,
    skills: &str,
) -> RunRequest {
    let mut request = RunRequest::new("Summarise the stable house rules in one sentence.");
    request.difficulty = Difficulty::Trivial;
    request.system = system.to_string();
    request.memory = memory.to_string();
    request.skills = skills.to_string();
    request.volatile_context = vec![
        format!("run_id={run_id}"),
        format!("prepared_at={prepared_at}"),
    ];
    request
}

fn long_layers() -> (String, String, String) {
    (
        format!(
            "You are Hutch, a careful local assistant.\n{}",
            "Follow the stable operating rules. ".repeat(120)
        ),
        format!(
            "Shared memory for this bot.\n{}",
            "Remember the user's stated preferences. ".repeat(100)
        ),
        format!(
            "Skills available for this run.\n{}",
            "Use plain language and cite the source. ".repeat(100)
        ),
    )
}

fn cached_openrouter_server() -> MockServer {
    let calls = Arc::new(AtomicUsize::new(0));
    MockServer::start(Arc::new(move |request| {
        if request.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                "Relace",
                PROMPT_RATE,
                COMPLETION_RATE,
                CACHE_RATE,
            ));
        }
        let body = request.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let call = calls.fetch_add(1, Ordering::SeqCst);
        let prefix_bytes = body
            .get("messages")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("content"))
            .and_then(Json::as_str)
            .map(str::len)
            .unwrap_or(0);
        let cached = if call == 0 || prefix_bytes < MIN_CACHE_PREFIX_BYTES {
            0
        } else {
            800
        };
        let cost = (1000 - cached) as f64 * PROMPT_RATE
            + cached as f64 * CACHE_RATE
            + 10.0 * COMPLETION_RATE;
        MockResponse::json(chat_body(
            &format!("gen-{}", call + 1),
            &model,
            Some("Relace"),
            "PONG",
            1000,
            10,
            cached,
            Some(cost),
        ))
    }))
}

fn chat_bodies(server: &MockServer) -> Vec<Json> {
    server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .map(|request| request.json())
        .collect()
}

fn message_content(body: &Json, index: usize) -> String {
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|items| items.get(index))
        .and_then(|item| item.get("content"))
        .and_then(Json::as_str)
        .expect("message content")
        .to_string()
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
        .unmapped
        .iter()
        .find(|record| {
            record.get("reason").and_then(Json::as_str) == Some("prompt cache measurement")
        })
        .and_then(|record| record.get("raw"))
        .expect("cache measurement record")
}

fn assert_matching_prefix(chats: &[Json]) -> String {
    assert_eq!(chats.len(), 2);
    let first = message_content(&chats[0], 0);
    let second = message_content(&chats[1], 0);
    assert_eq!(first.as_bytes(), second.as_bytes());
    assert!(first.len() > 8_000, "prefix {} bytes", first.len());
    let system_at = first.find("[system]").expect("system");
    let memory_at = first.find("[memory]").expect("memory");
    let skills_at = first.find("[skills]").expect("skills");
    assert!(system_at < memory_at && memory_at < skills_at);
    assert!(!first.contains("run-baseline"));
    assert!(!first.contains("run-repeat"));
    let volatile_first = message_content(&chats[0], 1);
    let volatile_second = message_content(&chats[1], 1);
    assert!(volatile_first.contains("run-baseline"));
    assert!(volatile_second.contains("run-repeat"));
    assert_ne!(volatile_first, volatile_second);
    first
}

fn print_run_line(label: &str, run: &str, cost: &Json, cache: &Json, input_cost: f64, total: f64) {
    println!(
        "{label} run={run} input_tokens={} cached_input_tokens={} cache_read_tokens={} cache_read_state={} cache_mechanism={} input_cost_usd={input_cost:.12} computed_usd={total:.12}",
        cost.get("input_tokens").and_then(Json::as_u64).unwrap(),
        cost.get("cached_input_tokens")
            .and_then(Json::as_u64)
            .unwrap(),
        cache
            .get("cache_read_tokens")
            .and_then(Json::as_u64)
            .unwrap(),
        cache
            .get("cache_read_state")
            .and_then(Json::as_str)
            .unwrap(),
        cache.get("mechanism").and_then(Json::as_str).unwrap()
    );
}

fn assert_and_print_comparison(
    baseline_id: &str,
    repeat_id: &str,
    baseline_cost: &Json,
    repeat_cost: &Json,
    baseline_cache: &Json,
    repeat_cache: &Json,
    prefix: &str,
) {
    let baseline_input = stored_input_cost_usd(baseline_cost).expect("baseline input cost");
    let repeat_input = stored_input_cost_usd(repeat_cost).expect("repeat input cost");
    assert!((baseline_input - 0.00002).abs() < 1e-12, "{baseline_input}");
    assert!((repeat_input - 0.000016).abs() < 1e-12, "{repeat_input}");
    assert!(repeat_input < baseline_input);
    let baseline_total = baseline_cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("baseline total");
    let repeat_total = repeat_cost
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("repeat total");
    assert!(repeat_total < baseline_total);
    println!(
        "prefix_byte_identical=true prefix_bytes={} prefix_sha256={}",
        prefix.len(),
        baseline_cache
            .get("prefix_sha256")
            .and_then(Json::as_str)
            .expect("prefix sha")
    );
    println!("evidence_basis=scripted_provider_fixture (no live provider credential available)");
    print_run_line(
        "baseline",
        baseline_id,
        baseline_cost,
        baseline_cache,
        baseline_input,
        baseline_total,
    );
    print_run_line(
        "repeat",
        repeat_id,
        repeat_cost,
        repeat_cache,
        repeat_input,
        repeat_total,
    );
    println!("repeat_input_cost_lower=true");
}

fn openrouter_router(dir: &TestDir, server: &MockServer) -> (Router, Arc<Store>) {
    let provider = openrouter_record(
        server.url(),
        vec![cached_model("vendor/cheap", Some("implicit"))],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        openrouter_credentials(),
    );
    (router, store)
}

fn assert_two_run_records(
    baseline_cost: &Json,
    repeat_cost: &Json,
    baseline_cache: &Json,
    repeat_cache: &Json,
) {
    assert_eq!(
        baseline_cost
            .get("cached_input_tokens")
            .and_then(Json::as_u64),
        Some(0)
    );
    assert_eq!(
        repeat_cost
            .get("cached_input_tokens")
            .and_then(Json::as_u64),
        Some(800)
    );
    assert_eq!(
        baseline_cache.get("prefix_sha256"),
        repeat_cache.get("prefix_sha256")
    );
    assert_eq!(
        baseline_cache
            .get("prefix_layers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(3)
    );
    assert_eq!(
        repeat_cache.get("mechanism").and_then(Json::as_str),
        Some("pass_through")
    );
    assert_eq!(
        repeat_cache.get("cache_read_state").and_then(Json::as_str),
        Some("measured")
    );
    assert_eq!(
        repeat_cache
            .get("unpriced_cache_tokens")
            .and_then(Json::as_u64),
        Some(0)
    );
}

#[test]
fn two_runs_record_cache_reads_and_lower_input_cost_from_store() {
    let dir = TestDir::new("cache-two-runs");
    let server = cached_openrouter_server();
    let (router, store) = openrouter_router(&dir, &server);
    let (system, memory, skills) = long_layers();
    let baseline = router
        .run_task(layered_request(
            "run-baseline",
            "2026-12-15T00:00:01Z",
            &system,
            &memory,
            &skills,
        ))
        .expect("baseline")
        .to_json();
    let repeat = router
        .run_task(layered_request(
            "run-repeat",
            "2026-12-15T00:00:02Z",
            &system,
            &memory,
            &skills,
        ))
        .expect("repeat")
        .to_json();
    let prefix = assert_matching_prefix(&chat_bodies(&server));
    let baseline_detail = store.run(&run_id(&baseline)).expect("detail").expect("run");
    let repeat_detail = store.run(&run_id(&repeat)).expect("detail").expect("run");
    let baseline_cost = cost_record(&baseline_detail);
    let repeat_cost = cost_record(&repeat_detail);
    let baseline_cache = cache_record(&baseline_detail);
    let repeat_cache = cache_record(&repeat_detail);
    assert_two_run_records(baseline_cost, repeat_cost, baseline_cache, repeat_cache);
    assert_and_print_comparison(
        &run_id(&baseline),
        &run_id(&repeat),
        baseline_cost,
        repeat_cost,
        baseline_cache,
        repeat_cache,
        &prefix,
    );
}
