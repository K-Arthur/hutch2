//! A routine fires on the real pinned ZeroClaw (run with --ignored).
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use zeroclaw_real_support::RealHarness;

fn tick(h: &RealHarness, now: &str) {
    h.channel
        .as_ref()
        .expect("channel")
        .scheduler_tick(now)
        .expect("tick");
}

fn newest_firing(h: &RealHarness, id: &str) -> Json {
    let (status, firings) = h.call("GET", &format!("/v1/routines/{id}/runs"), None, "");
    assert_eq!(status, 200, "{firings}");
    firings
        .as_array()
        .and_then(|items| items.first().cloned())
        .unwrap_or(Json::Null)
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_routine_fires_on_the_real_engine_and_its_history_shows_it_succeeded() {
    let h = RealHarness::new("zc-routine-real");
    h.create_agent("alpha");
    let body = r#"{"id":"count-turns","name":"Count turns","agent":"alpha","enabled":true,"schedule":{"kind":"at","at":"2030-01-01T10:00:00Z"},"steps":[{"kind":"agent_turn","instruction":"COUNT"}]}"#;
    let (status, created) = h.call("POST", "/v1/routines", Some("real-routine-create"), body);
    assert_eq!(status, 201, "{created}");
    tick(&h, "2030-01-01T10:00:05Z");
    let deadline = Instant::now() + Duration::from_secs(90);
    let firing = loop {
        tick(&h, "2030-01-01T10:00:10Z");
        let firing = newest_firing(&h, "count-turns");
        if firing.get("completion_status").and_then(Json::as_str) == Some("succeeded") {
            break firing;
        }
        assert!(
            Instant::now() < deadline,
            "the routine never succeeded: {firing}"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    let run_id = firing
        .get("attempts")
        .and_then(Json::as_array)
        .and_then(|attempts| {
            attempts
                .iter()
                .find_map(|attempt| attempt.get("run_id").and_then(Json::as_str))
        })
        .expect("run id")
        .to_string();
    let text = h.agent_text(&run_id);
    assert!(
        text.contains("USER_TURNS"),
        "the model did not answer the routine: {text}"
    );
    assert!(
        h.model
            .calls()
            .iter()
            .any(|call| call.get("last_user").and_then(Json::as_str) == Some("COUNT")),
        "the routine's instruction never reached the model"
    );
}
