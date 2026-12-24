#[path = "support/mod.rs"]
mod support;

use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};

use support::wait_until;
use voice::{Harness, call, get_json, post_json, read_sse, runs, snapshot, wait_state};

#[path = "voice_support/mod.rs"]
mod voice;

fn start_session(port: u16) -> String {
    let started = Instant::now();
    let (status, body) = call(
        port,
        "POST",
        "/v1/voice/sessions",
        &[("Idempotency-Key", "voice-start")],
        Some(r#"{"bot_id":"default"}"#),
    );
    assert_eq!(status, 201, "start session: {body}");
    assert!(started.elapsed() < Duration::from_secs(3));
    let created = json::parse(&body).expect("json");
    assert_eq!(
        created.get("state").and_then(Json::as_str),
        Some("listening")
    );
    created
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string()
}

fn assert_sse_states(port: u16, session_id: &str) {
    let events = read_sse(
        port,
        &format!("/v1/voice/sessions/{session_id}/events?after=0"),
    );
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    for expected in ["voice.partial", "voice.final", "voice.state"] {
        assert!(names.contains(&expected), "{names:?}");
    }
    let states: Vec<String> = events
        .iter()
        .filter(|(name, _)| name == "voice.state")
        .filter_map(|(_, payload)| {
            payload
                .get("state")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect();
    for expected in ["listening", "thinking", "speaking", "interrupted"] {
        assert!(states.contains(&expected.to_string()), "{states:?}");
    }
    let seqs: Vec<u64> = events
        .iter()
        .filter_map(|(_, payload)| payload.get("seq").and_then(Json::as_u64))
        .collect();
    assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]), "{seqs:?}");
}

fn assert_run_cancelled(port: u16) {
    let runs = runs(port);
    let first = runs
        .as_array()
        .and_then(|items| items.first())
        .expect("run recorded");
    assert_eq!(first.get("terminal").and_then(Json::as_bool), Some(true));
    let run_state = first
        .get("state")
        .and_then(Json::as_str)
        .unwrap_or_default();
    assert!(
        matches!(run_state, "cancelled" | "interrupted"),
        "expected cancelled run, got {run_state}"
    );
}

fn assert_barge_recovery(port: u16, session_id: &str) {
    wait_state(port, session_id, "speaking", Duration::from_secs(4));
    let recovered = wait_until(Duration::from_secs(5), || {
        let current = snapshot(port, session_id);
        current.get("state").and_then(Json::as_str) == Some("listening")
            && current.get("epoch").and_then(Json::as_u64) == Some(2)
    });
    assert!(
        recovered,
        "session did not recover: {}",
        snapshot(port, session_id)
    );
    let final_snapshot = snapshot(port, session_id);
    assert!(final_snapshot.get("run_id") == Some(&Json::Null));
    assert!(final_snapshot.get("error") == Some(&Json::Null));
    assert_sse_states(port, session_id);
    assert_run_cancelled(port);
}

fn assert_stop_cleans_up(harness: &Harness, session_id: &str) {
    let port = harness.port;
    assert!(wait_until(Duration::from_secs(1), || {
        harness.app_data.join("voice/host.pid").exists()
    }));
    let (status, body) = call(
        port,
        "DELETE",
        &format!("/v1/voice/sessions/{session_id}"),
        &[],
        None,
    );
    assert_eq!(status, 202, "stop session: {body}");
    assert!(wait_until(Duration::from_secs(2), || {
        !harness.app_data.join("voice/host.pid").exists()
    }));
    let (status, _) = get_json(port, &format!("/v1/voice/sessions/{session_id}"));
    assert_eq!(status, 404);
    let (_, view) = get_json(port, "/v1/voice/status");
    assert_eq!(
        view.get("engine_running").and_then(Json::as_bool),
        Some(false)
    );
    assert!(view.get("active_session") == Some(&Json::Null));
}

#[test]
fn voice_session_listen_turn_barge_in_and_clean_stop() {
    let config = r#"{
        "utterance": "hello hutch",
        "utterance_delay_ms": 20,
        "first_frame_on_text": true,
        "barge_after_ms": 80,
        "acp_turn_delay_ms": 900,
        "pid_file": "host.pid"
    }"#;
    let harness = Harness::new("voice-barge", config, true);
    let port = harness.port;
    let (status, view) = get_json(port, "/v1/voice/status");
    assert_eq!(status, 200, "status: {view}");
    assert_eq!(
        view.get("engine_running").and_then(Json::as_bool),
        Some(false)
    );
    assert!(view.get("active_session") == Some(&Json::Null));

    let session_id = start_session(port);
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("voice_session_active")
    );
    assert_barge_recovery(port, &session_id);
    assert_stop_cleans_up(&harness, &session_id);
}

fn assert_interrupt_settles(port: u16, session_id: &str) {
    let (status, body) = post_json(
        port,
        &format!("/v1/voice/sessions/{session_id}/interrupt"),
        "{}",
    );
    assert_eq!(status, 202, "interrupt: {body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("state")
            .and_then(Json::as_str),
        Some("interrupted")
    );
    let settled = wait_until(Duration::from_secs(4), || {
        snapshot(port, session_id)
            .get("state")
            .and_then(Json::as_str)
            == Some("listening")
    });
    assert!(
        settled,
        "interrupt did not settle: {}",
        snapshot(port, session_id)
    );
}

fn assert_control_routes(port: u16, session_id: &str) {
    let (status, body) = post_json(
        port,
        &format!("/v1/voice/sessions/{session_id}/mute"),
        r#"{"muted":true}"#,
    );
    assert_eq!(status, 200, "mute: {body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("muted")
            .and_then(Json::as_bool),
        Some(true)
    );
    let (status, body) = post_json(
        port,
        &format!("/v1/voice/sessions/{session_id}/mode"),
        r#"{"mode":"push_to_talk"}"#,
    );
    assert_eq!(status, 200, "mode: {body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("session_mode")
            .and_then(Json::as_str),
        Some("push_to_talk")
    );
    let (status, body) = post_json(
        port,
        &format!("/v1/voice/sessions/{session_id}/talk"),
        r#"{"held":true}"#,
    );
    assert_eq!(status, 200, "talk: {body}");
    let (status, _) = post_json(
        port,
        &format!("/v1/voice/sessions/{session_id}/mode"),
        r#"{"mode":"bogus"}"#,
    );
    assert_eq!(status, 400);
}

#[test]
fn voice_manual_interrupt_mute_mode_and_talk_routes() {
    let config = r#"{
        "utterance": "hello hutch",
        "utterance_delay_ms": 20,
        "first_frame_on_text": true,
        "acp_turn_delay_ms": 2500
    }"#;
    let harness = Harness::new("voice-interrupt", config, true);
    let port = harness.port;
    let session_id = start_session(port);
    wait_state(port, &session_id, "speaking", Duration::from_secs(4));
    assert_interrupt_settles(port, &session_id);
    assert_control_routes(port, &session_id);
    let (status, _) = call(
        port,
        "DELETE",
        &format!("/v1/voice/sessions/{session_id}"),
        &[],
        None,
    );
    assert_eq!(status, 202);
}

#[test]
fn voice_rapid_consecutive_interrupts_settle_cleanly() {
    let config = r#"{
        "utterance": "hello hutch",
        "utterance_delay_ms": 20,
        "first_frame_on_text": true,
        "acp_turn_delay_ms": 2500
    }"#;
    let harness = Harness::new("voice-rapid-interrupt", config, true);
    let port = harness.port;
    let session_id = start_session(port);
    wait_state(port, &session_id, "speaking", Duration::from_secs(4));
    let mut last_epoch = 1;
    for _ in 0..5 {
        let (status, body) = post_json(
            port,
            &format!("/v1/voice/sessions/{session_id}/interrupt"),
            "{}",
        );
        assert_eq!(status, 202, "interrupt: {body}");
        let parsed = json::parse(&body).expect("json");
        let epoch = parsed.get("epoch").and_then(Json::as_u64).unwrap_or(0);
        assert!(
            epoch > last_epoch,
            "epoch must advance: {epoch} <= {last_epoch}"
        );
        last_epoch = epoch;
    }
    let settled = wait_until(Duration::from_secs(4), || {
        let current = snapshot(port, &session_id);
        current.get("state").and_then(Json::as_str) == Some("listening")
            && current.get("epoch").and_then(Json::as_u64) == Some(last_epoch)
    });
    assert!(
        settled,
        "rapid interrupts did not settle: {}",
        snapshot(port, &session_id)
    );
    assert_run_cancelled(port);
    let (status, _) = call(
        port,
        "DELETE",
        &format!("/v1/voice/sessions/{session_id}"),
        &[],
        None,
    );
    assert_eq!(status, 202);
}
