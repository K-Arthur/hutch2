//! Creator Studio queue actions: the approve chain mirrors the desktop's, the
//! pre-flight gate blocks approval, and cancel never touches a published post.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::work::creator_actions::{
    ApproveStep, CancelAction, Preflight, approve_steps, cancel_action,
};
use hutch_tui::worker;
use serde_json::{Value, json};

type Log = Arc<Mutex<Vec<(String, String)>>>;

fn read_request(stream: &mut std::net::TcpStream) -> (String, String) {
    let mut data = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&data).to_string();
        if let Some(split) = text.find("\r\n\r\n") {
            let length = text[..split]
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if data.len() >= split + 4 + length {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&data).to_string();
    let line = text.lines().next().unwrap_or("").to_string();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    (format!("{method} {path}"), body)
}

fn mock_daemon(preflight: Value, expected: usize) -> (u16, Log, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().unwrap().port();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    let handle = thread::spawn(move || {
        for stream in listener.incoming().take(expected).flatten() {
            let mut s = stream;
            let (request, body) = read_request(&mut s);
            seen.lock().unwrap().push((request.clone(), body));
            let reply = if request.contains("/preflight") {
                preflight.to_string()
            } else if request.contains("/v1/media/jobs") {
                json!({ "jobs": [] }).to_string()
            } else if request.contains("/v1/media/projects") {
                json!({ "projects": [] }).to_string()
            } else if request.starts_with("GET /v1/studio/overview") {
                json!({ "plans": [], "workflows": [] }).to_string()
            } else {
                json!({ "ok": true, "bundle_dir": "exports/item" }).to_string()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });
    (port, log, handle)
}

fn clean_preflight() -> Value {
    json!({ "item_id": "i1", "blocked": false, "summary": { "pass": 5, "warn": 0, "fail": 0 }, "checks": [] })
}

fn blocked_preflight() -> Value {
    json!({
        "item_id": "i1", "blocked": true, "summary": { "pass": 3, "warn": 1, "fail": 2 },
        "checks": [
            { "id": "duration", "label": "Duration", "status": "fail", "detail": "0:75 is over the 0:60 Shorts limit" },
            { "id": "loudness", "label": "Loudness", "status": "warn", "detail": "-11 LUFS" },
            { "id": "thumbnail", "label": "Thumbnail", "status": "fail", "detail": "No thumbnail set" },
            { "id": "aspect", "label": "Aspect ratio", "status": "pass", "detail": "9:16" }
        ]
    })
}

fn recv_action(rx: &std::sync::mpsc::Receiver<AppEvent>) -> Result<String, String> {
    loop {
        match rx.recv_timeout(Duration::from_secs(3)).expect("event") {
            AppEvent::CreatorAction(result) => return result.map_err(|p| p.text()),
            _ => continue,
        }
    }
}

fn paths(log: &Log) -> Vec<String> {
    log.lock().unwrap().iter().map(|(r, _)| r.clone()).collect()
}

#[test]
fn approve_walks_each_state_to_scheduled_and_approved() {
    use ApproveStep::*;
    assert_eq!(
        approve_steps("idea").unwrap(),
        [Draft, Submit, Schedule, Approve]
    );
    assert_eq!(approve_steps("draft").unwrap(), [Submit, Schedule, Approve]);
    assert_eq!(approve_steps("review").unwrap(), [Schedule, Approve]);
    assert_eq!(approve_steps("scheduled").unwrap(), [Approve]);
    assert_eq!(approve_steps("failed").unwrap(), [Reschedule, Approve]);
    assert_eq!(approve_steps("missed").unwrap(), [Reschedule, Approve]);
}

#[test]
fn approve_refuses_posts_that_already_went_out() {
    for state in ["publishing", "published", "drafted_in_app"] {
        let error = approve_steps(state).unwrap_err();
        assert!(error.contains(&state.replace('_', " ")), "{error}");
    }
    assert!(approve_steps("archived").unwrap_err().contains("archived"));
}

#[test]
fn cancel_releases_a_scheduled_slot_and_deletes_anything_earlier() {
    assert_eq!(
        cancel_action("scheduled").unwrap(),
        CancelAction::ReleaseSlot
    );
    for state in ["idea", "draft", "review", "failed", "missed"] {
        assert_eq!(
            cancel_action(state).unwrap(),
            CancelAction::DeleteDraft,
            "{state}"
        );
    }
    for state in ["publishing", "published", "drafted_in_app"] {
        assert!(cancel_action(state).is_err(), "{state}");
    }
}

#[test]
fn preflight_summary_names_the_failing_checks_only() {
    let pre = Preflight::from_json(&blocked_preflight());
    assert!(pre.blocked);
    assert_eq!(pre.summary(), "3 pass · 1 warn · 2 fail");
    let text = pre.failing_text();
    assert!(
        text.contains("Duration: 0:75 is over the 0:60 Shorts limit"),
        "{text}"
    );
    assert!(text.contains("Thumbnail: No thumbnail set"), "{text}");
    assert!(
        !text.contains("Loudness") && !text.contains("Aspect"),
        "{text}"
    );
    assert!(!Preflight::from_json(&clean_preflight()).blocked);
}

#[test]
fn approve_command_runs_preflight_then_each_step_in_order() {
    let (port, log, server) = mock_daemon(clean_preflight(), 8);
    let (tx, rx) = std::sync::mpsc::channel();
    let cmd = worker::spawn_worker(DaemonClient::new("127.0.0.1", port, "tok"), tx);
    cmd.send(WorkerCommand::CreatorApproveItem {
        plan_id: "p1".into(),
        item_id: "i1".into(),
        state: "idea".into(),
        slot: "2026-12-28T17:00:00Z".into(),
    })
    .unwrap();
    let message = recv_action(&rx).expect("approved");
    assert_eq!(
        message,
        "approved and scheduled i1 for 2026-12-28T17:00:00Z"
    );
    cmd.send(WorkerCommand::Stop).unwrap();
    let _ = server.join();
    let base = "/v1/studio/plans/p1/items/i1";
    let all = paths(&log);
    assert_eq!(
        all[..5],
        [
            format!("GET {base}/preflight"),
            format!("POST {base}/draft"),
            format!("POST {base}/submit"),
            format!("POST {base}/schedule"),
            format!("POST {base}/approve"),
        ]
    );
    let bodies = log.lock().unwrap();
    let schedule: Value = serde_json::from_str(&bodies[3].1).unwrap();
    assert_eq!(schedule["scheduled_for"], "2026-12-28T17:00:00Z");
    assert_eq!(schedule["timezone"], "UTC");
    let approve: Value = serde_json::from_str(&bodies[4].1).unwrap();
    assert_eq!(approve["approved"], true);
    assert_eq!(approve["decided_by"], "tui");
}

#[test]
fn a_blocked_preflight_stops_before_any_state_change() {
    let (port, log, server) = mock_daemon(blocked_preflight(), 4);
    let (tx, rx) = std::sync::mpsc::channel();
    let cmd = worker::spawn_worker(DaemonClient::new("127.0.0.1", port, "tok"), tx);
    cmd.send(WorkerCommand::CreatorApproveItem {
        plan_id: "p1".into(),
        item_id: "i1".into(),
        state: "draft".into(),
        slot: "2026-12-28T17:00:00Z".into(),
    })
    .unwrap();
    let error = recv_action(&rx).unwrap_err();
    assert!(
        error.contains("blocked by pre-flight: Duration: 0:75"),
        "{error}"
    );
    assert!(
        !error.contains("i1"),
        "the item id only pushes the reasons off screen: {error}"
    );
    assert!(
        error.contains("Duration: 0:75") && error.contains("Thumbnail: No thumbnail set"),
        "{error}"
    );
    cmd.send(WorkerCommand::Stop).unwrap();
    drop(server);
    let all = paths(&log);
    assert!(
        all.iter().all(|r| r.starts_with("GET")),
        "no state change was sent: {all:?}"
    );
}

#[test]
fn cancel_command_releases_the_slot_or_deletes_the_draft() {
    let (port, log, server) = mock_daemon(clean_preflight(), 8);
    let (tx, rx) = std::sync::mpsc::channel();
    let cmd = worker::spawn_worker(DaemonClient::new("127.0.0.1", port, "tok"), tx);
    cmd.send(WorkerCommand::CreatorCancelItem {
        plan_id: "p1".into(),
        item_id: "i1".into(),
        state: "scheduled".into(),
    })
    .unwrap();
    assert_eq!(
        recv_action(&rx).unwrap(),
        "released the schedule slot for i1"
    );
    cmd.send(WorkerCommand::CreatorCancelItem {
        plan_id: "p1".into(),
        item_id: "i2".into(),
        state: "draft".into(),
    })
    .unwrap();
    assert_eq!(recv_action(&rx).unwrap(), "cancelled draft i2");
    cmd.send(WorkerCommand::Stop).unwrap();
    drop(server);
    let all = paths(&log);
    assert_eq!(all[0], "POST /v1/studio/plans/p1/items/i1/approve");
    let first = log.lock().unwrap()[0].1.clone();
    let body: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(body["approved"], false);
    assert!(
        all.contains(&"DELETE /v1/studio/plans/p1/items/i2".to_string()),
        "{all:?}"
    );
}

#[test]
fn check_command_reports_the_preflight_without_changing_anything() {
    let (port, log, server) = mock_daemon(blocked_preflight(), 1);
    let (tx, rx) = std::sync::mpsc::channel();
    let cmd = worker::spawn_worker(DaemonClient::new("127.0.0.1", port, "tok"), tx);
    cmd.send(WorkerCommand::CreatorPreflightItem {
        plan_id: "p1".into(),
        item_id: "i1".into(),
    })
    .unwrap();
    let message = recv_action(&rx).unwrap();
    assert!(
        message.starts_with("pre-flight: 3 pass · 1 warn · 2 fail"),
        "{message}"
    );
    assert!(message.contains("Thumbnail: No thumbnail set"), "{message}");
    cmd.send(WorkerCommand::Stop).unwrap();
    let _ = server.join();
    assert_eq!(paths(&log), ["GET /v1/studio/plans/p1/items/i1/preflight"]);
}
