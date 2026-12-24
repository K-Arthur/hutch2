#[path = "support/mod.rs"]
mod support;

use std::time::Duration;

use hutch_daemon::json::{self, Json};

use support::wait_until;
use voice::{
    ASR_MODEL, Harness, TTS_MODEL, call, get_json, install_model_markers, post_json, read_sse,
    write_config,
};

#[path = "voice_support/mod.rs"]
mod voice;

fn assert_devices_and_validation(port: u16) {
    assert_devices(port);
    assert_invalid_start_requests(port);
}

fn assert_devices(port: u16) {
    let (status, view) = get_json(port, "/v1/voice/status");
    assert_eq!(status, 200);
    assert_eq!(view.get("available").and_then(Json::as_bool), Some(true));
    assert_eq!(
        view.get("engine_running").and_then(Json::as_bool),
        Some(false)
    );
    let (status, devices) = get_json(port, "/v1/voice/devices");
    assert_eq!(status, 200, "devices: {devices}");
    assert_eq!(
        devices
            .get("input")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("id"))
            .and_then(Json::as_str),
        Some("mic-1")
    );
    let (status, body) = post_json(
        port,
        "/v1/voice/devices",
        r#"{"input":"mic-1","output":"out-1"}"#,
    );
    assert_eq!(status, 200, "select devices: {body}");
    let (_, devices) = get_json(port, "/v1/voice/devices");
    assert_eq!(
        devices
            .get("selected")
            .and_then(|selected| selected.get("input"))
            .and_then(Json::as_str),
        Some("mic-1")
    );
}

fn assert_invalid_start_requests(port: u16) {
    let (status, body) = post_json(port, "/v1/voice/sessions", r#"{"mode":"cloud"}"#);
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("voice_cloud_not_available")
    );
    let (status, body) = post_json(port, "/v1/voice/sessions", r#"{"barge_in":"yes"}"#);
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("invalid_field")
    );
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("voice_model_missing")
    );
}

fn assert_devices_error(port: u16, app_data: &std::path::Path) {
    write_config(
        app_data,
        r#"{"manual":true,"devices_error":{"code":"voice_device_unavailable","message":"no mic"}}"#,
    );
    let (status, body) = call(port, "GET", "/v1/voice/devices", &[], None);
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("voice_device_unavailable")
    );
    write_config(app_data, r#"{"manual":true}"#);
}

fn assert_install_success(port: u16) {
    let path = format!("/v1/voice/models/{TTS_MODEL}/install");
    let (status, body) = post_json(port, &path, r#"{"source":"/tmp/fake.tar.bz2"}"#);
    assert_eq!(status, 202, "install: {body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("model_id")
            .and_then(Json::as_str),
        Some(TTS_MODEL)
    );
    let installed = wait_until(Duration::from_secs(3), || {
        let (_, models) = get_json(port, "/v1/voice/models");
        models
            .get("models")
            .and_then(Json::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("id").and_then(Json::as_str) == Some(TTS_MODEL))
            })
            .and_then(|item| item.get("installed"))
            .and_then(Json::as_bool)
            == Some(true)
    });
    assert!(
        installed,
        "model did not install: {}",
        get_json(port, "/v1/voice/models").1
    );
    let events = read_sse(port, "/v1/voice/events?after=0");
    let phases: Vec<String> = events
        .iter()
        .filter(|(name, _)| name == "voice.model")
        .filter_map(|(_, payload)| {
            payload
                .get("phase")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect();
    for expected in ["downloading", "verifying", "extracting", "installed"] {
        assert!(phases.contains(&expected.to_string()), "{phases:?}");
    }
    let (status, _) = post_json(port, "/v1/voice/models/nope/install", "{}");
    assert_eq!(status, 404);
    let (status, _) = call(
        port,
        "DELETE",
        &format!("/v1/voice/models/{TTS_MODEL}"),
        &[],
        None,
    );
    assert_eq!(status, 204);
}

fn assert_install_failure(port: u16, app_data: &std::path::Path) {
    write_config(
        app_data,
        r#"{"manual":true,"install_exit":1,"install_events":[{"phase":"downloading","bytes_done":0,"bytes_total":10},{"phase":"failed","bytes_done":0,"bytes_total":10,"message":"checksum mismatch"}]}"#,
    );
    let (status, _) = post_json(port, &format!("/v1/voice/models/{TTS_MODEL}/install"), "{}");
    assert_eq!(status, 202);
    let failed = wait_until(Duration::from_secs(3), || {
        let (_, models) = get_json(port, "/v1/voice/models");
        models
            .get("jobs")
            .and_then(Json::as_array)
            .and_then(|jobs| jobs.first())
            .and_then(|job| job.get("state"))
            .and_then(Json::as_str)
            == Some("failed")
    });
    assert!(failed, "install failure not reported");
}

fn assert_start_expired_error(port: u16, app_data: &std::path::Path) {
    install_model_markers(app_data);
    write_config(
        app_data,
        r#"{"manual":true,"fail_start":{"code":"voice_device_unavailable","message":"no default audio device"}}"#,
    );
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        json::parse(&body)
            .expect("json")
            .get("code")
            .and_then(Json::as_str),
        Some("voice_device_unavailable")
    );
    let (_, view) = get_json(port, "/v1/voice/status");
    assert!(view.get("active_session") == Some(&Json::Null));
    assert_eq!(
        view.get("engine_running").and_then(Json::as_bool),
        Some(false)
    );
    let (status, _) = call(
        port,
        "DELETE",
        &format!("/v1/voice/models/{ASR_MODEL}"),
        &[],
        None,
    );
    assert_eq!(status, 204);
}

#[test]
fn voice_models_devices_and_error_routes() {
    let harness = Harness::new("voice-routes", r#"{"manual":true}"#, false);
    let port = harness.port;
    let app_data = harness.app_data.clone();
    assert_devices_and_validation(port);
    assert_devices_error(port, &app_data);
    assert_install_success(port);
    assert_install_failure(port, &app_data);
    assert_start_expired_error(port, &app_data);
}

#[test]
fn voice_daemon_shutdown_releases_host() {
    let harness = Harness::new(
        "voice-shutdown",
        r#"{"manual":true,"pid_file":"shutdown.pid"}"#,
        true,
    );
    let port = harness.port;
    let app_data = harness.app_data.clone();
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 201, "{body}");
    assert!(wait_until(Duration::from_secs(2), || {
        app_data.join("voice/shutdown.pid").exists()
    }));
    drop(harness);
    assert!(wait_until(Duration::from_secs(3), || {
        !app_data.join("voice/shutdown.pid").exists()
    }));
}

#[test]
fn voice_host_crash_cancels_active_run_and_surfaces_error() {
    let config = r#"{
        "utterance": "hello hutch",
        "utterance_delay_ms": 10,
        "first_frame_on_text": true,
        "acp_turn_delay_ms": 3000,
        "exit_after_text_ms": 30
    }"#;
    let harness = Harness::new("voice-crash", config, true);
    let port = harness.port;
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 201, "{body}");
    let created = json::parse(&body).expect("json");
    let session_id = created
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string();
    let path = format!("/v1/voice/sessions/{session_id}");
    let failed = wait_until(Duration::from_secs(4), || {
        let (_, snapshot) = get_json(port, &path);
        snapshot.get("state").and_then(Json::as_str) == Some("error")
            && snapshot
                .get("error")
                .and_then(|error| error.get("code"))
                .and_then(Json::as_str)
                == Some("voice_host_disconnected")
    });
    assert!(
        failed,
        "host crash not surfaced: {}",
        get_json(port, &path).1
    );
    let run_terminal = wait_until(Duration::from_secs(4), || {
        let (_, runs) = get_json(port, "/v1/runs?limit=5");
        runs.as_array()
            .and_then(|items| items.first())
            .is_some_and(|run| {
                run.get("terminal").and_then(Json::as_bool) == Some(true)
                    && matches!(
                        run.get("state").and_then(Json::as_str),
                        Some("cancelled" | "interrupted")
                    )
            })
    });
    assert!(
        run_terminal,
        "run did not cancel after host crash: {}",
        get_json(port, "/v1/runs?limit=5").1
    );
    let (status, _) = call(port, "DELETE", &path, &[], None);
    assert_eq!(status, 202);
}

#[test]
fn voice_restart_recovers_after_host_crash_without_explicit_delete() {
    let config = r#"{
        "utterance": "hello hutch",
        "utterance_delay_ms": 10,
        "first_frame_on_text": true,
        "acp_turn_delay_ms": 2000,
        "exit_after_text_ms": 30
    }"#;
    let harness = Harness::new("voice-recover-crash", config, true);
    let port = harness.port;
    let app_data = harness.app_data.clone();
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 201, "{body}");
    let first_id = json::parse(&body)
        .expect("json")
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string();
    let first_path = format!("/v1/voice/sessions/{first_id}");
    assert!(wait_until(Duration::from_secs(4), || {
        get_json(port, &first_path)
            .1
            .get("state")
            .and_then(Json::as_str)
            == Some("error")
    }));
    write_config(&app_data, r#"{"manual":true}"#);
    let (status, body) = post_json(port, "/v1/voice/sessions", "{}");
    assert_eq!(status, 201, "expected restart recovery after crash: {body}");
    let second_id = json::parse(&body)
        .expect("json")
        .get("session_id")
        .and_then(Json::as_str)
        .expect("second id")
        .to_string();
    assert_ne!(first_id, second_id);
    let (status, _) = call(
        port,
        "DELETE",
        &format!("/v1/voice/sessions/{second_id}"),
        &[],
        None,
    );
    assert_eq!(status, 202);
}
