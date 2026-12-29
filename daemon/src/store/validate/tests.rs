use super::*;
use crate::store::payload;

fn event(event_type: crate::store::EventType, payload: Json) -> Json {
    Json::object(vec![
        ("event_id", Json::string("evt-1")),
        ("schema_version", Json::string("1.0.0")),
        ("store_seq", Json::from(1)),
        ("run_id", Json::string("run-1")),
        ("run_seq", Json::from(1)),
        ("session_id", Json::string("session-1")),
        ("type", Json::string(event_type.as_str())),
        ("occurred_at", Json::string("2026-12-11T00:00:00Z")),
        ("recorded_at", Json::string("2026-12-11T00:00:00Z")),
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

#[test]
fn accepts_a_valid_run_started() {
    let payload = payload::run_started(&payload::RunStarted {
        prompt: "hello".to_string(),
        bot_id: "default".to_string(),
        backend: "zeroclaw".to_string(),
        provider: "provider".to_string(),
        model: "model".to_string(),
        routing_chain: vec![],
        routing_index: 0,
        routing_variant: None,
        request_id: "req-1".to_string(),
        turn: 1,
    });
    validate_event(&event(crate::store::EventType::RunStarted, payload)).expect("valid");
}

#[test]
fn rejects_an_unknown_event_type_and_missing_fields() {
    let payload = payload::run_started(&payload::RunStarted {
        prompt: "hello".to_string(),
        bot_id: "default".to_string(),
        backend: "zeroclaw".to_string(),
        provider: "provider".to_string(),
        model: "model".to_string(),
        routing_chain: vec![],
        routing_index: 0,
        routing_variant: None,
        request_id: "req-1".to_string(),
        turn: 1,
    });
    let mut valid_event = event(crate::store::EventType::RunStarted, payload);
    if let Json::Object(entries) = &mut valid_event
        && let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "type")
    {
        *value = Json::string("run.paused");
    }
    assert!(validate_event(&valid_event).is_err());
    let mut empty = event(crate::store::EventType::RunStarted, Json::object(vec![]));
    if let Json::Object(entries) = &mut empty
        && let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "type")
    {
        *value = Json::string("run.started");
    }
    assert!(validate_event(&empty).is_err());
}

#[test]
fn rejects_unpriced_cost_with_a_zero() {
    let cost = Json::object(vec![
        ("cost_id", Json::string("cost-1")),
        ("basis", Json::string("hutch_computed")),
        ("generation_id", Json::Null),
        ("serving_endpoint", Json::Null),
        ("model", Json::string("model")),
        ("provider", Json::string("provider")),
        ("input_tokens", Json::from(1)),
        ("output_tokens", Json::from(1)),
        ("cached_input_tokens", Json::from(0)),
        ("total_tokens", Json::from(2)),
        ("priced_tokens", Json::from(0)),
        ("unpriced_tokens", Json::from(2)),
        ("pricing_available", Json::from(false)),
        ("unit_prices", Json::Null),
        ("computed_usd", Json::from(0.0)),
        ("provider_cost_usd", Json::Null),
        ("reconciliation", Json::string("unavailable")),
    ]);
    assert!(validate_cost_record(&cost).is_err());
}

#[test]
fn accepts_the_v19_computer_approval_conformance_records() {
    for line in include_str!("../../../../contracts/conformance/v1.9-records.jsonl").lines() {
        if line.trim().is_empty() {
            continue;
        }
        let record = crate::json::parse(line).expect("v1.9 conformance json");
        validate_event(&record).expect("v1.9 computer approval record");
    }
}
