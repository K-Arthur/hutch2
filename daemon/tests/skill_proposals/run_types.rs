use hutch_daemon::json::Json;
use hutch_daemon::proposals::run_type::{RunType, classify};

fn started(run_id: &str, kind: &str, reference: &str) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("type", Json::string("run.started")),
        (
            "source",
            Json::object(vec![
                ("kind", Json::string(kind)),
                ("ref", Json::string(reference)),
            ]),
        ),
    ])
}

fn unmapped(run_id: &str, source: &str, reason: &str, raw: Json) -> Json {
    Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("record_kind", Json::string("unmapped")),
        ("source", Json::string(source)),
        ("reason", Json::string(reason)),
        ("raw", raw),
    ])
}

fn assert_started_cases() {
    let cases = [
        ("r-int", "hutch", "supervisor", RunType::Interactive),
        ("r-channel", "hutch", "channel:telegram", RunType::Channel),
        ("r-schedule", "hutch", "schedule:alpha", RunType::Scheduled),
        (
            "r-trigger",
            "hutch",
            "trigger:alpha:0",
            RunType::EventTriggered,
        ),
        (
            "r-watch",
            "hutch",
            "trigger:watch:alpha:files",
            RunType::WatcherWoken,
        ),
        ("r-coding", "acp", "opencode", RunType::Coding),
    ];
    for (run_id, kind, reference, expected) in cases {
        assert_eq!(
            classify(&[started(run_id, kind, reference)], run_id),
            expected
        );
    }
}

fn assert_record_cases() {
    let watch = unmapped(
        "r-watch2",
        "hutch:scheduler",
        "trigger run",
        Json::object(vec![("trigger_kind", Json::string("watch"))]),
    );
    assert_eq!(
        classify(
            &[started("r-watch2", "hutch", "trigger:alpha:0"), watch],
            "r-watch2"
        ),
        RunType::WatcherWoken
    );
    let binding = unmapped(
        "r-code2",
        "hutch:coding",
        "coding run binding",
        Json::object(vec![("binding_kind", Json::string("coding_run_binding"))]),
    );
    assert_eq!(classify(&[binding], "r-code2"), RunType::Coding);
}

#[test]
fn every_run_type_is_classified_from_its_transcript() {
    assert_started_cases();
    assert_record_cases();
}
