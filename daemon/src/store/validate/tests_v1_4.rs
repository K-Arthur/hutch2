use super::*;
use crate::json;

const RUN_STARTED: &str = r#"{"prompt":"hello","bot_id":"default","backend":"zeroclaw","provider":"provider","model":"model","routing":{"fallback_chain":[],"fallback_index":0,"variant":null},"request_id":"req-1","turn":1}"#;
const COST: &str = r#"{"cost_id":"cost-v14","basis":"hutch_computed","generation_id":null,"serving_endpoint":null,"model":"model","provider":"provider","input_tokens":2,"output_tokens":1,"cached_input_tokens":0,"cache_write_input_tokens":300,"cache_write_rate_per_token":0.00000375,"total_tokens":3,"priced_tokens":3,"unpriced_tokens":0,"pricing_available":true,"unit_prices":{"prompt":0.000003,"completion":0.000015,"cache_read":0.0000003},"computed_usd":0.001125,"provider_cost_usd":null,"reconciliation":"unavailable"}"#;
const CHECK: &str =
    r#"{"kind":"test","command":["python3"],"exit_code":0,"passed":true,"output_tail":"ok"}"#;
const SELF_REVIEW: &str = r#"{"agent_prompted":true,"agent_response":"SELF_REVIEW: PASS","agent_passed":true,"deterministic":{"test_files_unchanged":true,"changed_test_files":[],"created_files":[],"scratch_files":[],"reproduction_rerun":[{"kind":"test","command":["python3","-m","unittest"],"exit_code":0,"passed":true,"output_tail":"OK"}]},"passed":true}"#;

fn parse(text: &str) -> Json {
    json::parse(text).expect("json fixture")
}

fn envelope(kind: &str, version: &str, payload: Json) -> Json {
    Json::object(vec![
        ("event_id", Json::string("evt-v14-1")),
        ("schema_version", Json::string(version)),
        ("store_seq", Json::from(1u64)),
        ("run_id", Json::string("run-v14")),
        ("run_seq", Json::from(1u32)),
        ("session_id", Json::Null),
        ("type", Json::string(kind)),
        ("occurred_at", Json::string("2026-12-18T00:00:00Z")),
        ("recorded_at", Json::string("2026-12-18T00:00:01Z")),
        (
            "source",
            Json::object(vec![
                ("kind", Json::string("hutch")),
                ("ref", Json::string("test")),
                ("seq", Json::Null),
                ("direction", Json::Null),
            ]),
        ),
        ("payload", payload),
    ])
}

fn with_field(mut value: Json, key: &str, replacement: Json) -> Json {
    if let Json::Object(entries) = &mut value {
        if let Some((_, item)) = entries.iter_mut().find(|(name, _)| name == key) {
            *item = replacement;
        } else {
            entries.push((key.to_string(), replacement));
        }
    }
    value
}

fn budget_tick(cost: Json) -> Json {
    Json::object(vec![
        ("cost", cost),
        ("run_total_usd", Json::from(0.001125)),
        ("session_total_usd", Json::from(0.001125)),
    ])
}

fn cache_measurement() -> Json {
    parse(
        r#"{"provider":"anthropic","model":"claude-cheap","generation_id":"msg-1","serving_endpoint":null,"mechanism":"explicit","prefix_layers":["system"],"prefix_bytes":128,"prefix_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","cache_read_state":"measured","cache_read_tokens":1500,"cache_read_field":"usage.cache_read_input_tokens","cache_rate_per_token":0.0000003,"unpriced_cache_tokens":0,"cost_id":"cost-v14","cache_write_state":"measured","cache_write_tokens":300,"cache_write_field":"usage.cache_creation_input_tokens","cache_write_rate_per_token":0.00000375,"cache_write_rate_source":"models.dev rate sheet cost.cache_write","unpriced_cache_write_tokens":0,"cache_write_cost_usd":0.001125}"#,
    )
}

fn coding_checks() -> Json {
    parse(&format!(
        r#"{{"artifact_kind":"coding_checks","configured":true,"passed":true,"statement":null,"max_fix_attempts":2,"fix_attempts":[],"checks":[{CHECK}],"self_review":{SELF_REVIEW},"recorded_at":"2026-12-18T00:00:01Z"}}"#
    ))
}

#[test]
fn accepts_v14_conformance_records_and_all_schema_versions() {
    for line in include_str!("../../../../contracts/conformance/v1.4-records.jsonl").lines() {
        if line.trim().is_empty() {
            continue;
        }
        let record = json::parse(line).expect("record json");
        if record.get("record_kind").and_then(Json::as_str) == Some("unmapped") {
            validate_unmapped(&record).expect("v1.4 unmapped record");
        } else {
            validate_event(&record).expect("v1.4 record");
        }
    }
    for version in [
        "1.0.0", "1.1.0", "1.2.0", "1.3.0", "1.4.0", "1.5.0", "1.6.0", "1.7.0", "1.8.0", "1.9.0",
    ] {
        let record = envelope("run.started", version, parse(RUN_STARTED));
        validate_event(&record).expect("prior schema version accepted");
    }
    let future = envelope("run.started", "1.10.0", parse(RUN_STARTED));
    assert!(validate_event(&future).is_err());
}

#[test]
fn run_started_accepts_cap_snapshot_and_client_origin() {
    let payload = with_field(
        with_field(parse(RUN_STARTED), "run_cap_usd", Json::from(0.5)),
        "origin",
        parse(r#"{"platform":"phone"}"#),
    );
    let record = envelope("run.started", "1.4.0", payload);
    validate_event(&record).expect("extras valid");
    let bad_origin = parse(r#"{"platform":"toaster"}"#);
    let bad_payload = with_field(parse(RUN_STARTED), "origin", bad_origin);
    assert!(validate_event(&envelope("run.started", "1.4.0", bad_payload)).is_err());
}

#[test]
fn budget_tick_accepts_cache_write_cost_fields_and_legacy_omission() {
    let cost = parse(COST);
    validate_event(&envelope("budget.tick", "1.4.0", budget_tick(cost.clone())))
        .expect("write cost");
    let mut legacy = cost;
    if let Json::Object(entries) = &mut legacy {
        entries.retain(|(key, _)| {
            key != "cache_write_input_tokens" && key != "cache_write_rate_per_token"
        });
    }
    validate_event(&envelope("budget.tick", "1.3.0", budget_tick(legacy))).expect("legacy cost");
    let bad = with_field(parse(COST), "cache_write_rate_per_token", Json::from(-0.1));
    assert!(validate_event(&envelope("budget.tick", "1.4.0", budget_tick(bad))).is_err());
}

#[test]
fn cache_measurement_accepts_cache_write_fields_and_legacy_absence() {
    let payload = cache_measurement();
    validate_event(&envelope("cache.measurement", "1.4.0", payload.clone()))
        .expect("write measurement");
    let mut legacy = payload;
    if let Json::Object(entries) = &mut legacy {
        entries.retain(|(key, _)| {
            !key.starts_with("cache_write_")
                && key != "cost_id"
                && key != "unpriced_cache_write_tokens"
        });
    }
    validate_event(&envelope("cache.measurement", "1.3.0", legacy)).expect("legacy measurement");
    let bad = with_field(cache_measurement(), "cache_write_tokens", Json::from(-1));
    assert!(validate_event(&envelope("cache.measurement", "1.4.0", bad)).is_err());
}

#[test]
fn diff_artifact_accepts_coding_checks_variants_and_rejects_bad_shapes() {
    validate_event(&envelope("diff.artifact", "1.4.0", coding_checks())).expect("configured");
    let plain = parse(
        r#"{"artifact_kind":"coding_checks","configured":false,"passed":true,"statement":"no lint or test commands configured for this workspace","max_fix_attempts":2,"fix_attempts":[],"checks":[],"self_review":{"agent_prompted":false,"skipped_reason":"no lint or test commands configured"},"recorded_at":"2026-12-18T00:00:01Z"}"#,
    );
    validate_event(&envelope("diff.artifact", "1.4.0", plain)).expect("plain");
    let failed = parse(
        r#"{"artifact_kind":"coding_checks","configured":true,"passed":false,"statement":null,"error":"checks.json is malformed","recorded_at":"2026-12-18T00:00:01Z"}"#,
    );
    validate_event(&envelope("diff.artifact", "1.4.0", failed)).expect("config error");
    let bad = with_field(
        coding_checks(),
        "self_review",
        parse(r#"{"agent_prompted":true}"#),
    );
    assert!(validate_event(&envelope("diff.artifact", "1.4.0", bad)).is_err());
}

#[test]
fn unmapped_records_accept_v14_version() {
    let record = parse(&format!(
        r#"{{"schema_version":"1.4.0","store_seq":1,"run_id":"run-v14","run_seq":1,"record_kind":"unmapped","source":"hutch:coding","reason":"coding checks and self-review","raw":{cost},"mapped":false,"recorded_at":"2026-12-18T00:00:01Z"}}"#,
        cost = coding_checks()
    ));
    validate_unmapped(&record).expect("v1.4 unmapped");
}
