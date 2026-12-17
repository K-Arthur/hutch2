use hutch_daemon::json::Json;
use hutch_daemon::store::{EventType, RecordDraft, Source};

use crate::harness::{APPROVAL_SCRIPT, Harness};

#[test]
fn run_detail_response_projects_context_accounting_and_origin() {
    let harness = Harness::new("detail-contract", APPROVAL_SCRIPT);
    let run_id = harness.create_run("delete the disposable file", "detail-contract-run");
    harness.wait_for_pending(Some(&run_id));
    harness
        .store()
        .append(RecordDraft::new(
            EventType::ContextCondense,
            &run_id,
            "2026-12-17T00:00:00Z",
            Source::hutch("hutch:context"),
            condense_payload(),
        ))
        .expect("context condense event");
    let detail = harness.get_ok(&format!("/v1/runs/{run_id}/detail"));
    assert_context_accounting(&detail);
    assert_origin(&detail);
}

fn condense_payload() -> Json {
    Json::object(vec![
        ("event", Json::string("context.condense")),
        (
            "threshold",
            Json::object(vec![
                ("basis", Json::string("fraction_of_context_length")),
                ("fraction", Json::from(0.7)),
                ("context_length", Json::from(400u64)),
                ("threshold_tokens", Json::from(280u64)),
            ]),
        ),
        ("before_tokens", Json::from(320u64)),
        ("after_tokens", Json::from(120u64)),
        ("before_bytes", Json::from(1280u64)),
        ("after_bytes", Json::from(480u64)),
        ("original_tokens", Json::from(420u64)),
        ("layer_one_tokens", Json::from(300u64)),
        ("chunks", Json::from(1u64)),
        ("request_cap_tokens", Json::from(4096u64)),
        (
            "span",
            Json::object(vec![
                ("index", Json::from(0u64)),
                ("messages", Json::from(4u64)),
                ("source_sha256", Json::string("aa")),
            ]),
        ),
        (
            "model_used",
            Json::object(vec![
                ("provider", Json::string("test")),
                ("model", Json::string("cheap-model")),
            ]),
        ),
    ])
}

fn assert_context_accounting(detail: &Json) {
    let accounting = detail
        .get("context_accounting")
        .expect("context_accounting in response");
    let expected = [
        ("original_tokens", 420u64),
        ("layer_one_tokens", 300),
        ("after_tokens", 120),
        ("context_length", 400),
        ("threshold_tokens", 280),
        ("condense_count", 1),
    ];
    for (field, value) in expected {
        assert_eq!(
            accounting.get(field).and_then(Json::as_u64),
            Some(value),
            "{field}"
        );
    }
    assert_eq!(
        accounting.get("blocked").and_then(Json::as_bool),
        Some(false)
    );
}

fn assert_origin(detail: &Json) {
    let origin = detail
        .get("run")
        .and_then(|run| run.get("origin"))
        .expect("run origin in response");
    assert_eq!(origin.get("ref").and_then(Json::as_str), Some("supervisor"));
    assert_eq!(
        origin.get("kind").and_then(Json::as_str),
        Some("supervisor")
    );
}
