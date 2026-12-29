#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hutch_daemon::bots::config::{self, BotConfig, MemoryConfig, Schedule};
use hutch_daemon::bots::handoff::{self, Handoff, HandoffDeclaration, MainChat};
use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ProviderKind, Router, Tier};

use support::*;

fn router_env(name: &str, captured: Arc<Mutex<Vec<Json>>>) -> (TestDir, MockServer, Router) {
    let dir = TestDir::new(name);
    let sink = Arc::clone(&captured);
    let server = MockServer::start(Arc::new(move |request| {
        if request.path.ends_with("/chat/completions") {
            let body = request.json();
            sink.lock().expect("capture").push(body.clone());
            let model = body.get("model").and_then(Json::as_str).unwrap_or("");
            return MockResponse::json(chat_body("gen-1", model, None, "DONE", 100, 10, 0, None));
        }
        MockResponse::status(404, error_body("unexpected path"))
    }));
    let provider = provider_record(
        "openai",
        ProviderKind::OpenAi,
        &format!("{}/v1", server.url()),
        "env:OPENAI_TEST",
        vec![model(
            "gpt-cheap",
            Tier::Cheap,
            100_000,
            0.0000001,
            0.000001,
            &[],
            &["none"],
        )],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openai"], default_rules(), BTreeMap::new()),
    );
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with("env:OPENAI_TEST", "open-secret"));
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials);
    let bot = BotConfig {
        id: "worker".to_string(),
        name: "Worker".to_string(),
        face: "resident-worker".to_string(),
        job_description: "Runs jobs".to_string(),
        persona: "WORKER-PERSONA".to_string(),
        tools: vec!["shell".to_string()],
        workspace: "work/worker".to_string(),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    };
    config::save(&dir.app_data(), &bot).expect("save bot");
    (dir, server, router)
}

fn message_content(body: &Json, index: usize) -> String {
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|messages| messages.get(index))
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .expect("message content")
        .to_string()
}

fn main_chat() -> MainChat {
    MainChat {
        chat_id: "main-chat".to_string(),
        items: vec![
            handoff::ChatItem {
                id: "item-1".to_string(),
                label: "Budget".to_string(),
                content: "DECLARED-BUDGET: cap is $50".to_string(),
            },
            handoff::ChatItem {
                id: "item-2".to_string(),
                label: "Deadline".to_string(),
                content: "DECLARED-DEADLINE: Friday 17:00".to_string(),
            },
            handoff::ChatItem {
                id: "secret".to_string(),
                label: "Private chat".to_string(),
                content: "UNDECLARED-SECRET: do not pass this".to_string(),
            },
        ],
    }
}

fn declaration() -> HandoffDeclaration {
    HandoffDeclaration {
        from_chat: "main-chat".to_string(),
        to_bot: "worker".to_string(),
        task: "Prepare the note".to_string(),
        item_ids: vec!["item-1".to_string(), "item-2".to_string()],
    }
}

fn assert_context(prefix: &str, volatile: &str, view: &Handoff) {
    assert!(prefix.contains("WORKER-PERSONA") && prefix.contains("WORKER-MEMORY"));
    assert!(!prefix.contains("DECLARED-BUDGET") && !prefix.contains("UNDECLARED-SECRET"));
    assert!(!volatile.contains("UNDECLARED-SECRET"));
    assert_eq!(volatile.matches("[handoff item ").count(), 2);
    assert!(volatile.contains("[handoff item item-1] Budget\nDECLARED-BUDGET: cap is $50"));
    assert!(volatile.contains("[handoff item item-2] Deadline\nDECLARED-DEADLINE: Friday 17:00"));
    for entry in view.entries() {
        assert!(volatile.contains(entry.as_str()), "missing passed item");
    }
    assert!(volatile.ends_with("Prepare the note"));
    assert!(volatile.find("item-1").expect("item-1") < volatile.find("item-2").expect("item-2"));
}

fn assert_record(app_data: &std::path::Path, outcome: &Json, view: &Handoff) {
    let store = open_store(app_data);
    let detail = store
        .run(&run_id(outcome))
        .expect("detail")
        .expect("job run");
    let record = detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:handoff")
                && record.get("reason").and_then(Json::as_str) == Some("job-chat hand-off")
        })
        .expect("handoff record");
    let view_json = view.to_json();
    assert_eq!(record.get("raw"), Some(&view_json));
    let shown = field(&view_json, &["items"])
        .as_array()
        .expect("shown items");
    assert_eq!(shown.len(), 2);
    let started = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
        .expect("run.started");
    assert_eq!(
        field(started, &["payload", "bot_id"]).as_str(),
        Some("worker")
    );
    assert_eq!(
        field(started, &["payload", "prompt"]).as_str(),
        Some("Prepare the note")
    );
}

#[test]
fn handoff_carries_only_its_declared_items_and_shows_them() {
    let captured: Arc<Mutex<Vec<Json>>> = Arc::new(Mutex::new(Vec::new()));
    let (dir, _server, router) = router_env("handoff-declared", Arc::clone(&captured));
    std::fs::create_dir_all(dir.app_data().join("memory/bots")).expect("memory dir");
    std::fs::write(
        dir.app_data().join("memory/bots/worker.md"),
        "WORKER-MEMORY",
    )
    .expect("worker memory");
    let (mut request, view) =
        handoff::build_request(&main_chat(), &declaration()).expect("build hand-off request");
    request.difficulty = Difficulty::Trivial;
    let outcome = router.run_task(request).expect("job run").to_json();
    let bodies = captured.lock().expect("capture").clone();
    assert_eq!(bodies.len(), 1);
    let prefix = message_content(&bodies[0], 0);
    let volatile = message_content(&bodies[0], 1);
    assert_context(&prefix, &volatile, &view);
    let view_json = view.to_json();
    for item in field(&view_json, &["items"]).as_array().expect("shown") {
        let id = item.get("id").and_then(Json::as_str).expect("id");
        let content = item.get("content").and_then(Json::as_str).expect("content");
        assert!(volatile.contains(&format!("[handoff item {id}]")) && volatile.contains(content));
    }
    assert_record(&dir.app_data(), &outcome, &view);
}

#[test]
fn handoff_rejects_unknown_or_duplicate_declared_items() {
    let chat = main_chat();
    let unknown = HandoffDeclaration {
        item_ids: vec!["missing".to_string()],
        ..declaration()
    };
    assert!(handoff::build_request(&chat, &unknown).is_err());
    let duplicate = HandoffDeclaration {
        item_ids: vec!["item-1".to_string(), "item-1".to_string()],
        ..declaration()
    };
    assert!(handoff::build_request(&chat, &duplicate).is_err());
    let mismatch = HandoffDeclaration {
        from_chat: "other".to_string(),
        ..declaration()
    };
    assert!(handoff::build_request(&chat, &mismatch).is_err());
}
