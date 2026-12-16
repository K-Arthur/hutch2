use hutch_daemon::json::Json;

use crate::harness::{
    Harness, OLLAMA_MODELS, closed_base, connect_local, ollama_server, read_json,
};

#[test]
fn local_probe_lists_what_the_server_serves_without_recording() {
    let harness = Harness::new("setup-local-list");
    let server = ollama_server(OLLAMA_MODELS);
    let (status, value) = connect_local(&harness, &server.base, None);
    assert_eq!(status, 200, "{value}");
    assert_eq!(value.get("connected").and_then(Json::as_bool), Some(false));
    assert_eq!(value.get("running").and_then(Json::as_bool), Some(true));
    let models = value
        .get("models")
        .and_then(Json::as_array)
        .expect("models");
    assert_eq!(models.len(), 1);
    assert_eq!(
        models[0].get("id").and_then(Json::as_str),
        Some("tiny:latest")
    );
    assert!(
        !harness.app_data().join("providers/ollama.json").exists(),
        "the probe wrote a provider record"
    );
}

#[test]
fn local_connect_records_the_selection_and_proves_a_completion() {
    let harness = Harness::new("setup-local-connect");
    let server = ollama_server(OLLAMA_MODELS);
    let (status, value) = connect_local(&harness, &server.base, Some("tiny:latest"));
    assert_eq!(status, 200, "{value}");
    assert_eq!(value.get("connected").and_then(Json::as_bool), Some(true));
    assert_eq!(value.get("provider").and_then(Json::as_str), Some("ollama"));
    assert_eq!(
        value.get("model").and_then(Json::as_str),
        Some("tiny:latest")
    );
    let test_run = value.get("test_run").expect("test run");
    let run_id = test_run
        .get("run_id")
        .and_then(Json::as_str)
        .expect("run id");
    assert!(!run_id.is_empty());
    assert_local_records(&harness, run_id);
    let view = harness.get("/v1/setup");
    let provider = view.get("provider").expect("provider");
    assert_eq!(
        provider.get("connected").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(provider.get("local").and_then(Json::as_bool), Some(true));
    assert_eq!(
        provider.get("test_run_id").and_then(Json::as_str),
        Some(run_id)
    );
    assert_eq!(
        view.get("setup_complete").and_then(Json::as_bool),
        Some(false),
        "setup is not complete before the workspace and the bot"
    );
}

fn assert_local_records(harness: &Harness, run_id: &str) {
    let record = read_json(&harness.app_data().join("providers/ollama.json"));
    let provider = record.get("provider").expect("provider");
    assert_eq!(provider.get("kind").and_then(Json::as_str), Some("ollama"));
    assert_eq!(
        provider
            .get("auth")
            .and_then(|auth| auth.get("method"))
            .and_then(Json::as_str),
        Some("none")
    );
    assert_eq!(
        provider
            .get("auth")
            .and_then(|auth| auth.get("credential_ref"))
            .and_then(Json::as_str),
        Some("env:HUTCH_LOCAL_AUTH_NONE")
    );
    let models = record
        .get("models")
        .and_then(Json::as_array)
        .expect("models");
    assert_eq!(
        models[0].get("id").and_then(Json::as_str),
        Some("tiny:latest")
    );
    let router = read_json(&harness.app_data().join("router.json"));
    let choice = router
        .get("bots")
        .and_then(|bots| bots.get("default"))
        .expect("default bot choice");
    assert_eq!(
        choice.get("provider").and_then(Json::as_str),
        Some("ollama")
    );
    assert_eq!(
        choice.get("model").and_then(Json::as_str),
        Some("tiny:latest")
    );
    assert_eq!(choice.get("sticky").and_then(Json::as_bool), Some(true));
    let rules = router
        .get("difficulty_rules")
        .and_then(Json::as_array)
        .expect("rules");
    assert!(rules.iter().any(|rule| {
        rule.get("difficulty").and_then(Json::as_str) == Some("standard")
            && rule.get("provider").and_then(Json::as_str) == Some("ollama")
            && rule.get("model").and_then(Json::as_str) == Some("tiny:latest")
    }));
    let marker = read_json(&harness.app_data().join("desktop/onboarding.json"));
    assert_eq!(
        marker.get("test_run_id").and_then(Json::as_str),
        Some(run_id)
    );
    assert_eq!(
        marker.get("provider").and_then(Json::as_str),
        Some("ollama")
    );
}

#[test]
fn local_connect_refuses_a_model_the_server_lacks() {
    let harness = Harness::new("setup-local-missing");
    let server = ollama_server(OLLAMA_MODELS);
    let (status, value) = connect_local(&harness, &server.base, Some("ghost"));
    assert_eq!(status, 400);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("local_model_missing")
    );
    let message = value
        .get("message")
        .and_then(Json::as_str)
        .expect("message");
    assert!(message.contains("tiny:latest"), "{message}");
    assert!(!harness.app_data().join("providers/ollama.json").exists());
}

#[test]
fn local_connect_states_no_models_and_not_running() {
    let harness = Harness::new("setup-local-states");
    let empty = ollama_server("[]");
    let (status, value) = connect_local(&harness, &empty.base, None);
    assert_eq!(status, 409);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("local_no_models")
    );
    let base = closed_base();
    let (status, value) = connect_local(&harness, &base, None);
    assert_eq!(status, 502);
    assert_eq!(
        value.get("code").and_then(Json::as_str),
        Some("local_not_running")
    );
    let message = value
        .get("message")
        .and_then(Json::as_str)
        .expect("message");
    assert!(message.contains("No Ollama server answered"), "{message}");
}
