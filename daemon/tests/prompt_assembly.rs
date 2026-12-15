#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ModelMetadata, ProviderKind, Router, RunRequest, Tier};
use hutch_daemon::sha256::sha256_hex;

use support::*;

fn layered_request(run_id: &str, prepared_at: &str) -> RunRequest {
    let mut request = RunRequest::new("Summarise the note in one sentence.");
    request.difficulty = Difficulty::Trivial;
    request.system = "You are Hutch.".to_string();
    request.memory = "About You: keeps notes short.".to_string();
    request.skills = "Use plain language.".to_string();
    request.volatile_context = vec![
        format!("run_id={run_id}"),
        format!("prepared_at={prepared_at}"),
    ];
    request
}

fn cache_model(id: &str, tier: Tier, mode: Option<&str>) -> ModelMetadata {
    let mut value = model(id, tier, 200_000, 0.000001, 0.000002, &[], &["none"]);
    if let Some(mode) = mode {
        value.caching.supported = true;
        value.caching.modes = vec![mode.to_string()];
    }
    value
}

fn anthropic_router(dir: &TestDir, url: &str, mode: Option<&str>) -> Router {
    let provider = provider_record(
        "anthropic",
        ProviderKind::Anthropic,
        &format!("{url}/v1"),
        "env:ANTHROPIC_TEST",
        vec![cache_model("claude-cheap", Tier::Cheap, mode)],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["anthropic"], default_rules(), BTreeMap::new()),
    );
    let credentials = Arc::new(MemoryCredentials::new().with("env:ANTHROPIC_TEST", "anth-secret"));
    make_router(&dir.app_data(), open_store(&dir.app_data()), credentials)
}

fn openai_router(dir: &TestDir, url: &str, mode: Option<&str>) -> Router {
    let provider = provider_record(
        "openai",
        ProviderKind::OpenAi,
        &format!("{url}/v1"),
        "env:OPENAI_TEST",
        vec![cache_model("gpt-cheap", Tier::Cheap, mode)],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openai"], default_rules(), BTreeMap::new()),
    );
    let credentials = Arc::new(MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"));
    make_router(&dir.app_data(), open_store(&dir.app_data()), credentials)
}

fn openrouter_router(dir: &TestDir, url: &str, mode: Option<&str>) -> Router {
    let provider = openrouter_record(url, vec![cache_model("vendor/cheap", Tier::Cheap, mode)]);
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), BTreeMap::new()),
    );
    make_router(
        &dir.app_data(),
        open_store(&dir.app_data()),
        openrouter_credentials(),
    )
}

fn request_bodies(server: &MockServer, suffix: &str) -> Vec<Json> {
    server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with(suffix))
        .map(|request| request.json())
        .collect()
}

fn anthropic_system_text(body: &Json) -> String {
    body.get("system")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("text"))
        .and_then(Json::as_str)
        .expect("system text block")
        .to_string()
}

fn user_content(body: &Json) -> String {
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("content"))
        .and_then(Json::as_str)
        .expect("user content")
        .to_string()
}

fn print_volatile_diff(prefix: &str, first: &str, second: &str) {
    let full_first = format!("{prefix}\n\n{first}");
    let full_second = format!("{prefix}\n\n{second}");
    assert_eq!(full_first.lines().count(), full_second.lines().count());
    let prefix_lines = prefix.lines().count();
    let mut differences = 0;
    for (index, (left, right)) in full_first.lines().zip(full_second.lines()).enumerate() {
        if left == right {
            continue;
        }
        let line = index + 1;
        assert!(
            line > prefix_lines,
            "stable prefix line {line} changed: {left} != {right}"
        );
        println!("diff line {line} (volatile tail): - {left}");
        println!("diff line {line} (volatile tail): + {right}");
        differences += 1;
    }
    assert!(differences > 0);
}

#[test]
fn two_runs_have_byte_identical_stable_prefixes_and_volatile_only_diff() {
    let dir = TestDir::new("prefix-diff");
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(anthropic_body("msg-1", model, "PONG", 100, 10))
    }));
    let router = anthropic_router(&dir, server.url(), Some("explicit"));
    let first = router
        .run_task(layered_request("run-baseline", "2026-12-15T00:00:01Z"))
        .expect("baseline")
        .to_json();
    let second = router
        .run_task(layered_request("run-repeat", "2026-12-15T00:00:02Z"))
        .expect("repeat")
        .to_json();
    assert_eq!(
        field(&first, &["cache_mechanism"]).as_str(),
        Some("explicit")
    );
    assert_eq!(
        field(&second, &["cache_mechanism"]).as_str(),
        Some("explicit")
    );
    let bodies = request_bodies(&server, "/messages");
    assert_eq!(bodies.len(), 2);
    let prefix_first = anthropic_system_text(&bodies[0]);
    let prefix_second = anthropic_system_text(&bodies[1]);
    assert_eq!(prefix_first.as_bytes(), prefix_second.as_bytes());
    let system_at = prefix_first.find("[system]").expect("system layer");
    let memory_at = prefix_first.find("[memory]").expect("memory layer");
    let skills_at = prefix_first.find("[skills]").expect("skills layer");
    assert!(system_at < memory_at && memory_at < skills_at);
    assert!(!prefix_first.contains("run_id="));
    assert!(!prefix_first.contains("prepared_at="));
    let volatile_first = user_content(&bodies[0]);
    let volatile_second = user_content(&bodies[1]);
    assert!(volatile_first.contains("run_id=run-baseline"));
    assert!(volatile_first.contains("prepared_at=2026-12-15T00:00:01Z"));
    assert!(volatile_second.contains("run_id=run-repeat"));
    assert_ne!(volatile_first, volatile_second);
    println!(
        "prefix_byte_identical=true prefix_bytes={} prefix_sha256={}",
        prefix_first.len(),
        sha256_hex(prefix_first.as_bytes())
    );
    print_volatile_diff(&prefix_first, &volatile_first, &volatile_second);
}

#[test]
fn explicit_anthropic_breakpoint_and_plain_system_without_caching() {
    let dir = TestDir::new("anthropic-shape");
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(anthropic_body("msg-1", model, "PONG", 100, 10))
    }));
    let router = anthropic_router(&dir, server.url(), Some("explicit"));
    let outcome = router
        .run_task(layered_request("run-1", "2026-12-15T00:00:01Z"))
        .expect("explicit run")
        .to_json();
    assert_eq!(
        field(&outcome, &["cache_mechanism"]).as_str(),
        Some("explicit")
    );
    let bodies = request_bodies(&server, "/messages");
    let system = bodies[0]
        .get("system")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .expect("system block");
    assert_eq!(
        system
            .get("cache_control")
            .and_then(|value| value.get("type"))
            .and_then(Json::as_str),
        Some("ephemeral")
    );
    assert!(anthropic_system_text(&bodies[0]).starts_with("[system]\nYou are Hutch."));
    assert!(user_content(&bodies[0]).contains("run_id=run-1"));

    let dir = TestDir::new("anthropic-plain");
    let bare = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(anthropic_body("msg-1", model, "PONG", 100, 10))
    }));
    let router = anthropic_router(&dir, bare.url(), None);
    let outcome = router
        .run_task(layered_request("run-1", "2026-12-15T00:00:01Z"))
        .expect("plain run")
        .to_json();
    assert_eq!(field(&outcome, &["cache_mechanism"]).as_str(), Some("none"));
    let bodies = request_bodies(&bare, "/messages");
    let system = bodies[0].get("system").and_then(Json::as_str);
    assert!(
        system
            .expect("plain system string")
            .starts_with("[system]\nYou are Hutch.")
    );
    assert!(!bodies[0].to_string().contains("cache_control"));
}

fn assert_system_then_user(body: &Json) {
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages[0].get("role").and_then(Json::as_str),
        Some("system")
    );
    assert_eq!(messages[1].get("role").and_then(Json::as_str), Some("user"));
    let system = messages[0]
        .get("content")
        .and_then(Json::as_str)
        .expect("system content");
    assert!(system.starts_with("[system]\nYou are Hutch."));
    assert!(!body.to_string().contains("cache_control"));
}

#[test]
fn implicit_openai_uses_system_then_user_messages() {
    let dir = TestDir::new("openai-implicit");
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(chat_body("chat-1", model, None, "PONG", 100, 10, 0, None))
    }));
    let router = openai_router(&dir, server.url(), Some("implicit"));
    let outcome = router
        .run_task(layered_request("run-1", "2026-12-15T00:00:01Z"))
        .expect("openai run")
        .to_json();
    assert_eq!(
        field(&outcome, &["cache_mechanism"]).as_str(),
        Some("implicit")
    );
    let bodies = request_bodies(&server, "/chat/completions");
    assert_system_then_user(&bodies[0]);
    let system = bodies[0]
        .get("messages")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("content"))
        .and_then(Json::as_str)
        .expect("system content");
    assert_eq!(
        system,
        "[system]\nYou are Hutch.\n\n[memory]\nAbout You: keeps notes short.\n\n[skills]\nUse plain language."
    );
}

#[test]
fn openrouter_pass_through_uses_standard_messages() {
    let dir = TestDir::new("openrouter-pass");
    let server = openrouter_server("Relace");
    let router = openrouter_router(&dir, server.url(), Some("implicit"));
    let outcome = router
        .run_task(layered_request("run-1", "2026-12-15T00:00:01Z"))
        .expect("openrouter run")
        .to_json();
    assert_eq!(
        field(&outcome, &["cache_mechanism"]).as_str(),
        Some("pass_through")
    );
    let bodies = request_bodies(&server, "/chat/completions");
    assert_system_then_user(&bodies[0]);
}

#[test]
fn no_mechanism_assembly_still_sends_stable_prefix() {
    let dir = TestDir::new("openai-none");
    let server = MockServer::start(Arc::new(|request| {
        let body = request.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        MockResponse::json(chat_body("chat-1", model, None, "PONG", 100, 10, 0, None))
    }));
    let router = openai_router(&dir, server.url(), None);
    let outcome = router
        .run_task(layered_request("run-1", "2026-12-15T00:00:01Z"))
        .expect("no mechanism run")
        .to_json();
    assert_eq!(field(&outcome, &["cache_mechanism"]).as_str(), Some("none"));
    let bodies = request_bodies(&server, "/chat/completions");
    assert_system_then_user(&bodies[0]);
}
