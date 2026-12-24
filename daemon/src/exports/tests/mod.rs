mod markdown_format;
mod private;
mod request;
mod support;

use crate::json::{self, Json};
use crate::store::Total;

use super::document::Counts;
use super::{ExportFormat, ExportOutcome, SessionInfo, document, export, markdown};
use support::*;

#[test]
fn empty_session_serializers_are_clean_and_honest() {
    let session = SessionInfo::default().to_json();
    let cost = Total::new();
    let doc = document::build_json(
        &session,
        &[],
        &Counts::default(),
        &cost,
        "2026-12-24T01:02:03Z",
        true,
        &[],
    );
    let parsed = json::parse(&doc.to_string()).expect("json");
    assert_eq!(
        parsed.get("export_schema").and_then(Json::as_str),
        Some("hutch.transcript.export")
    );
    assert_eq!(
        parsed.get("schema_version").and_then(Json::as_str),
        Some("1.0.0")
    );
    let totals = parsed.get("totals").expect("totals");
    assert_eq!(totals.get("records").and_then(Json::as_u64), Some(0));
    assert_eq!(
        totals
            .get("cost")
            .and_then(|value| value.get("known"))
            .and_then(Json::as_bool),
        Some(false)
    );
    let md = markdown::render(
        &session,
        &[],
        &Counts::default(),
        &cost,
        "2026-12-24T01:02:03Z",
        false,
        &[],
    );
    assert!(md.starts_with("---\n"));
    assert!(md.contains("run_count: 0\n"));
    assert!(md.contains("record_count: 0\n"));
    assert!(md.contains("total_cost: \"unknown\"\n"));
    assert!(md.contains("| Total cost | unknown |"));
    assert!(md.contains("# Untitled session"));
    assert!(!md.contains("$0"));
}

#[test]
fn json_export_is_deterministic_and_round_trips_records() {
    let dir = TempDir::new("json");
    let store = open(&dir);
    seeded_session(&store);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let req = request(
        ExportFormat::Json,
        &["run-1", "run-2"],
        "Standing desk comparison",
    );
    let first = export(
        &store,
        None,
        &scrubber,
        &req,
        Some(1.0),
        "2026-12-24T01:02:03Z",
    )
    .expect("export");
    let second = export(
        &store,
        None,
        &scrubber,
        &req,
        Some(1.0),
        "2026-12-24T01:02:03Z",
    )
    .expect("export again");
    assert_eq!(
        first.content, second.content,
        "byte-stable with fixed exported_at"
    );
    assert_eq!(
        first.filename,
        "hutch-session-standing-desk-comparison-20261224-010203.json"
    );
    assert_json_round_trip(&store, &first);
}

fn assert_json_round_trip(store: &crate::store::Store, first: &ExportOutcome) {
    let parsed = json::parse(&first.content).expect("json");
    let runs = parsed.get("runs").and_then(Json::as_array).expect("runs");
    assert_eq!(runs.len(), 2);
    let detail = store.run("run-1").expect("detail").expect("run");
    let exported_events = runs[0]
        .get("events")
        .and_then(Json::as_array)
        .expect("events");
    assert_eq!(exported_events.len(), detail.events.len());
    for (exported, original) in exported_events.iter().zip(detail.events.iter()) {
        assert_eq!(exported, original);
    }
    let unmapped = runs[0]
        .get("unmapped")
        .and_then(Json::as_array)
        .expect("unmapped");
    assert_eq!(unmapped.len(), 1);
    assert_eq!(
        unmapped[0]
            .get("raw")
            .and_then(|raw| raw.get("raw_field"))
            .and_then(Json::as_str),
        Some("kept verbatim")
    );
    let other = store.run("run-2").expect("detail").expect("run");
    let totals = parsed.get("totals").expect("totals");
    assert_eq!(totals.get("runs").and_then(Json::as_u64), Some(2));
    let expected = detail.events.len() + 1 + other.events.len();
    assert_eq!(
        totals.get("records").and_then(Json::as_u64),
        Some(expected as u64)
    );
    assert_eq!(first.record_count, expected);
}

#[test]
fn missing_run_reports_details_and_unknown_format_is_rejected() {
    let dir = TempDir::new("missing");
    let store = open(&dir);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let req = request(ExportFormat::Json, &["run-missing"], "missing");
    let error =
        export(&store, None, &scrubber, &req, None, "2026-12-24T01:02:03Z").expect_err("not found");
    assert_eq!(error.code, "run_not_found");
    assert_eq!(error.status, 404);
    let details = error.details.expect("details");
    assert_eq!(
        details.get("run_id").and_then(Json::as_str),
        Some("run-missing")
    );
    let parse_error = crate::exports::parse_request(
        &json::parse(r#"{"format":"pdf","run_ids":["run-1"]}"#).expect("json"),
    )
    .expect_err("invalid format");
    assert_eq!(parse_error.code, "invalid_format");
}
