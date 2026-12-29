#[path = "provider_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::provider::{
    BotChoice, CredentialStore, Difficulty, ProviderKind, Router, RunRequest, SystemHttp, Tier,
    key_limits_json, load_provider_file, load_providers, provider_path, provision_bot_key,
};
use hutch_daemon::store::Store;

use support::*;

fn costing_server() -> MockServer {
    MockServer::start(Arc::new(|req| {
        if req.path.ends_with("/keys") {
            let body = req.json();
            let name = body.get("name").and_then(Json::as_str).unwrap_or("bot");
            let bot = name.rsplit(':').next().unwrap_or("bot");
            assert_eq!(req.header("authorization"), Some("Bearer mgmt-secret"));
            return MockResponse::json(Json::object(vec![
                ("key", Json::string(format!("sk-or-{bot}"))),
                ("hash", Json::string(format!("hash-{bot}"))),
            ]));
        }
        if req.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body("Relace", 0.00000002, 0.0000005, 0.00000001));
        }
        let body = req.json();
        let model = body.get("model").and_then(Json::as_str).unwrap_or("");
        let (provider, cost) = if model.contains("ghost") {
            ("Ghost", None)
        } else {
            ("Relace", Some(0.000007))
        };
        MockResponse::json(chat_body(
            "gen-cost",
            model,
            Some(provider),
            "PONG",
            100,
            10,
            0,
            cost,
        ))
    }))
}

fn openrouter_record(
    url: &str,
    models: Vec<hutch_daemon::provider::ModelMetadata>,
) -> hutch_daemon::provider::ProviderRecord {
    provider_record(
        "openrouter",
        ProviderKind::OpenRouter,
        &format!("{url}/v1"),
        "env:OPENROUTER_TEST",
        models,
    )
}

fn costing_setup(dir: &TestDir) -> (MockServer, Router, Arc<Store>, PathBuf) {
    let server = costing_server();
    let provider = openrouter_record(
        server.url(),
        vec![
            model(
                "vendor/cheap",
                Tier::Cheap,
                100_000,
                0.0000001,
                0.000001,
                &[],
                &["none"],
            ),
            model(
                "vendor/ghost",
                Tier::Balanced,
                100_000,
                0.0000001,
                0.000001,
                &[],
                &["none"],
            ),
        ],
    );
    let mut bots = BTreeMap::new();
    bots.insert(
        "ghost".to_string(),
        BotChoice {
            sticky: true,
            provider: Some("openrouter".to_string()),
            model: Some("vendor/ghost".to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), bots),
    );
    let credentials = Arc::new(
        MemoryCredentials::new()
            .with("env:OPENROUTER_TEST", "open-secret")
            .with("env:MGMT", "mgmt-secret"),
    );
    let store = open_store(&dir.app_data());
    let router = make_router(&dir.app_data(), Arc::clone(&store), credentials);
    let workspace = dir.app_data().join("workspace");
    (server, router, store, workspace)
}

fn permission(workspace: &Path) -> Json {
    let summary = format!("path: {}/notes.txt", workspace.display());
    Json::object(vec![
        ("sessionId", Json::string("router-session")),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("kind", Json::string("allow_once")),
                    ("optionId", Json::string("allow-once")),
                ]),
                Json::object(vec![
                    ("kind", Json::string("reject_once")),
                    ("optionId", Json::string("reject-once")),
                ]),
            ]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-cap")),
                (
                    "rawInput",
                    Json::object(vec![("tool", Json::string("write_file"))]),
                ),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string(summary))]),
                    )])]),
                ),
            ]),
        ),
    ])
}

#[test]
fn live_cost_record_feeds_caps_and_a_low_cap_denies() {
    let dir = TestDir::new("cap");
    let (_server, router, store, workspace) = costing_setup(&dir);
    let mut request = RunRequest::new("costly task");
    request.difficulty = Difficulty::Trivial;
    let outcome = router.run_task(request).expect("run").to_json();
    let run_id = run_id(&outcome);
    let computed = outcome
        .get("computed_usd")
        .and_then(Json::as_f64)
        .expect("computed");
    assert!((computed - 0.000007).abs() < 1e-12, "{computed}");
    write_policy(&dir.app_data(), &workspace, r#"{"per_run_usd": 0.000001}"#);
    let gate = PolicyGate::open(&dir.app_data(), Arc::clone(&store)).expect("gate");
    let params = permission(&workspace);
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &run_id, "2026-12-15T12:00:00Z")
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("an over-cap action must deny")
    };
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
    assert_eq!(decision.matched_rule.id.as_deref(), Some("per_run_usd"));
}

#[test]
fn unknown_cost_live_tick_parks_under_a_cap() {
    let dir = TestDir::new("unknown-cap");
    let (_server, router, store, workspace) = costing_setup(&dir);
    support::write_bot_config(
        &dir.app_data(),
        "ghost",
        &workspace,
        &["read_file", "write_file", "shell", "http_request"],
    );
    let mut request = RunRequest::new("unknown cost task");
    request.difficulty = Difficulty::Trivial;
    request.bot_id = "ghost".to_string();
    let ghost = router.run_task(request).expect("ghost").to_json();
    assert_eq!(
        ghost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    write_policy(&dir.app_data(), &workspace, r#"{"per_run_usd": 0.5}"#);
    let gate = PolicyGate::open(&dir.app_data(), Arc::clone(&store)).expect("gate");
    let params = permission(&workspace);
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &run_id(&ghost), "2026-12-15T12:00:00Z")
        .expect("evaluate");
    let GateOutcome::Parked { decision, .. } = outcome else {
        panic!("unknown cost under a cap must park")
    };
    assert_eq!(decision.reason_code.as_str(), "park_cost_unknown");
}

fn key_setup(dir: &TestDir) -> (MockServer, Arc<MemoryCredentials>, Arc<Store>) {
    let server = costing_server();
    let provider = openrouter_record(
        server.url(),
        vec![model(
            "vendor/cheap",
            Tier::Cheap,
            100_000,
            0.0000001,
            0.000001,
            &[],
            &["none"],
        )],
    );
    let mut bots = BTreeMap::new();
    bots.insert(
        "bot-a".to_string(),
        BotChoice {
            sticky: true,
            provider: Some("openrouter".to_string()),
            model: Some("vendor/cheap".to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_config(&["openrouter"], default_rules(), bots),
    );
    let credentials = Arc::new(
        MemoryCredentials::new()
            .with("env:OPENROUTER_TEST", "open-secret")
            .with("env:MGMT", "mgmt-secret"),
    );
    let store = open_store(&dir.app_data());
    (server, credentials, store)
}

fn assert_no_secret_files(path: &Path, secrets: &[&str]) {
    let mut files = Vec::new();
    collect_files(path, &mut files);
    for entry in files {
        let bytes = std::fs::read(&entry).expect("read app-data file");
        let text = String::from_utf8_lossy(&bytes);
        for secret in secrets {
            assert!(
                !text.contains(secret),
                "secret {secret} leaked into {}",
                entry.display()
            );
        }
    }
}

fn collect_files(path: &Path, files: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_files(&path, files);
            } else {
                files.push(path);
            }
        }
    }
}

fn provision_two(dir: &TestDir) -> (MockServer, Arc<MemoryCredentials>, Arc<Store>) {
    let (server, credentials, store) = key_setup(dir);
    for (bot, limit) in [("bot-a", 1.5), ("bot-b", 2.5)] {
        provision_bot_key(
            &dir.app_data(),
            "openrouter",
            bot,
            limit,
            "env:MGMT",
            Some(0.5),
            &SystemHttp,
            credentials.as_ref(),
        )
        .expect("provision");
    }
    (server, credentials, store)
}

#[test]
fn per_bot_keys_have_distinct_provider_side_limits() {
    let dir = TestDir::new("keys");
    let (server, _credentials, _store) = provision_two(&dir);
    let records = load_provider_file(&provider_path(&dir.app_data(), "openrouter"))
        .expect("provider")
        .bot_keys;
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].provider_spend_limit_usd, 1.5);
    assert_eq!(records[1].provider_spend_limit_usd, 2.5);
    assert_eq!(records[0].key_ref, "keychain:hutch/openrouter/bot-a");
    assert_eq!(records[1].key_ref, "keychain:hutch/openrouter/bot-b");
    let limits = key_limits_json(&load_providers(&dir.app_data()).expect("providers"));
    let limit_records = limits
        .get("records")
        .and_then(Json::as_array)
        .expect("limits");
    assert_eq!(limit_records.len(), 2);
    let mut sent: Vec<f64> = server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/keys"))
        .map(|request| request.json().get("limit").and_then(Json::as_f64).unwrap())
        .collect();
    sent.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(sent, vec![1.5, 2.5]);
}

#[test]
fn bot_run_uses_its_key_and_secrets_never_reach_files() {
    let dir = TestDir::new("key-run");
    let (server, credentials, store) = provision_two(&dir);
    let router = make_router(
        &dir.app_data(),
        Arc::clone(&store),
        Arc::clone(&credentials),
    );
    let mut request = RunRequest::new("bot task");
    request.bot_id = "bot-a".to_string();
    request.difficulty = Difficulty::Trivial;
    router.run_task(request).expect("bot-a run");
    let chats: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path.ends_with("/chat/completions"))
        .collect();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].header("authorization"), Some("Bearer sk-or-bot-a"));
    assert_eq!(
        credentials
            .provider_key_resolve("keychain:hutch/openrouter/bot-a")
            .expect("stored"),
        "sk-or-bot-a"
    );
    assert_no_secret_files(
        &dir.app_data(),
        &["sk-or-bot-a", "sk-or-bot-b", "mgmt-secret", "open-secret"],
    );
}
