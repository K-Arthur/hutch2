use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::work::creator_flow::{HardNoEdit, PlanDecision, PlanOutcome};
use hutch_tui::worker;
use serde_json::{Value, json};

type Log = Arc<Mutex<Vec<(String, Value)>>>;

struct Mock {
    port: u16,
    log: Log,
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl Mock {
    fn finish(self) -> Vec<(String, Value)> {
        thread::sleep(Duration::from_millis(100));
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.handle.join();
        self.log.lock().unwrap().clone()
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> (String, Value) {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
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
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    let mut parts = line.split_whitespace();
    let request = format!(
        "{} {}",
        parts.next().unwrap_or(""),
        parts.next().unwrap_or("")
    );
    (request, serde_json::from_str(body).unwrap_or(Value::Null))
}

/// Answers `"METHOD /path"` from `routes`; anything else is a 404 the test sees in the log.
fn mock(routes: Vec<(&'static str, Value)>) -> Mock {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().unwrap().port();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (seen, halt) = (Arc::clone(&log), Arc::clone(&stop));
    let handle = thread::spawn(move || {
        while !halt.load(Ordering::SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).ok();
            let (request, body) = read_request(&mut stream);
            seen.lock().unwrap().push((request.clone(), body));
            let found = routes.iter().find(|(key, _)| *key == request);
            let (status, reply) = match found {
                Some((_, value)) => ("200 OK", value.to_string()),
                None => (
                    "404 Not Found",
                    json!({ "code": "not_found", "message": request }).to_string(),
                ),
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    Mock {
        port,
        log,
        stop,
        handle,
    }
}

fn spawn(port: u16) -> (Sender<WorkerCommand>, Receiver<AppEvent>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (
        worker::spawn_worker(DaemonClient::new("127.0.0.1", port, "tok"), tx),
        rx,
    )
}

fn outcome(rx: &Receiver<AppEvent>) -> Result<PlanOutcome, String> {
    loop {
        match rx.recv_timeout(Duration::from_secs(5)).expect("an outcome") {
            AppEvent::CreatorPlanOutcome(result) => return result.map_err(|p| p.text()),
            _ => continue,
        }
    }
}

fn requests(log: &[(String, Value)]) -> Vec<&str> {
    log.iter().map(|(r, _)| r.as_str()).collect()
}

fn body<'a>(log: &'a [(String, Value)], request: &str) -> &'a Value {
    &log.iter()
        .find(|(r, _)| r == request)
        .unwrap_or_else(|| panic!("no {request} in {:?}", requests(log)))
        .1
}

fn project() -> Value {
    json!({
        "project_id": "prj_1", "name": "Launch", "canvas": { "width": 1920, "height": 1080 },
        "assets": { "a1": { "kind": "video", "path": "footage/raw/launch-short.mp4" } },
        "tracks": [{ "id": "v1", "kind": "video", "clips": [{ "id": "clip_1", "asset": "a1" }] }]
    })
}

fn started() -> Value {
    json!({ "edit_plan_id": "ep_1", "job": { "job_id": "job-7", "state": "queued" } })
}

fn decide(kind: PlanDecision) -> WorkerCommand {
    WorkerCommand::CreatorPlanDecide {
        plan_id: "ep_1".into(),
        project_id: "prj_1".into(),
        kind,
    }
}

fn finish(tx: Sender<WorkerCommand>, daemon: Mock) -> Vec<(String, Value)> {
    tx.send(WorkerCommand::Stop).unwrap();
    daemon.finish()
}

#[test]
fn approve_draft_approves_as_tui_then_renders_a_480p_draft_and_never_posts() {
    let daemon = mock(vec![
        ("POST /v1/media/edit-plans/ep_1/approve", json!({})),
        ("GET /v1/media/projects/prj_1", project()),
        ("POST /v1/media/edit-plans/ep_1/cut-and-render", started()),
        ("GET /v1/media/edit-plans", json!([])),
        ("GET /v1/media/style-profiles", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(decide(PlanDecision::ApproveDraft)).unwrap();
    let PlanOutcome::Rendering { job_id, notice } = outcome(&rx).expect("started") else {
        panic!("expected a started render");
    };
    assert_eq!(job_id, "job-7");
    assert!(notice.contains("draft render at 480p"), "{notice}");
    let log = finish(tx, daemon);
    assert_eq!(
        &requests(&log)[..3],
        [
            "POST /v1/media/edit-plans/ep_1/approve",
            "GET /v1/media/projects/prj_1",
            "POST /v1/media/edit-plans/ep_1/cut-and-render",
        ]
    );
    assert_eq!(
        body(&log, "POST /v1/media/edit-plans/ep_1/approve"),
        &json!({ "approved": true, "decided_by": "tui" })
    );
    let render = body(&log, "POST /v1/media/edit-plans/ep_1/cut-and-render");
    let output = render["output"].as_str().unwrap();
    assert!(
        output.starts_with("renders/launch-short-draft-480p-") && output.ends_with(".mp4"),
        "{output}"
    );
    assert_eq!(render["options"]["preview_max_width"], 854);
    assert!(
        requests(&log).iter().all(|r| !r.contains("/studio/")),
        "no Studio call: nothing is posted"
    );
}

#[test]
fn render_final_from_an_approved_plan_does_not_approve_again() {
    let daemon = mock(vec![
        ("GET /v1/media/projects/prj_1", project()),
        ("POST /v1/media/edit-plans/ep_1/cut-and-render", started()),
        ("GET /v1/media/edit-plans", json!([])),
        ("GET /v1/media/style-profiles", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(decide(PlanDecision::RenderFinal)).unwrap();
    outcome(&rx).expect("started");
    let log = finish(tx, daemon);
    assert!(
        requests(&log).iter().all(|r| !r.ends_with("/approve")),
        "{:?}",
        requests(&log)
    );
    let render = body(&log, "POST /v1/media/edit-plans/ep_1/cut-and-render");
    assert!(
        render["output"]
            .as_str()
            .unwrap()
            .starts_with("renders/launch-short-final-")
    );
    assert!(
        render["options"].get("preview_max_width").is_none(),
        "a final is full size"
    );
}

#[test]
fn reject_denies_the_plan_and_renders_nothing() {
    let daemon = mock(vec![
        ("POST /v1/media/edit-plans/ep_1/approve", json!({})),
        ("GET /v1/media/edit-plans", json!([])),
        ("GET /v1/media/style-profiles", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(decide(PlanDecision::Reject)).unwrap();
    assert!(matches!(outcome(&rx), Ok(PlanOutcome::Notice(text)) if text.contains("rejected")));
    let log = finish(tx, daemon);
    assert_eq!(
        body(&log, "POST /v1/media/edit-plans/ep_1/approve"),
        &json!({ "approved": false, "decided_by": "tui" })
    );
    assert!(requests(&log).iter().all(|r| !r.contains("cut-and-render")));
}

#[test]
fn a_refused_approval_is_reported_and_nothing_renders() {
    let daemon = mock(vec![
        ("GET /v1/media/edit-plans", json!([])),
        ("GET /v1/media/style-profiles", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(decide(PlanDecision::ApproveFinal)).unwrap();
    let error = outcome(&rx).expect_err("the mock has no approve route");
    assert!(
        error.contains("not_found") || error.contains("approve"),
        "{error}"
    );
    let log = finish(tx, daemon);
    assert!(
        requests(&log).iter().all(|r| !r.contains("cut-and-render")),
        "no render after a failed approval"
    );
}

#[test]
fn a_revision_sends_one_change_against_the_plan_hash_and_never_approves_the_difference() {
    let daemon = mock(vec![
        (
            "POST /v1/media/edit-plans/ep_1/revise",
            json!({ "diff": { "affected_segments": ["seg_01", "seg_02"] } }),
        ),
        ("GET /v1/media/edit-plans", json!([])),
        ("GET /v1/media/style-profiles", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    let change = json!({ "op": "update_cut", "segment_id": "seg_02", "action": "drop" });
    tx.send(WorkerCommand::CreatorPlanRevise {
        plan_id: "ep_1".into(),
        base_plan_hash: "sha256:abc".into(),
        change: change.clone(),
    })
    .unwrap();
    let Ok(PlanOutcome::Notice(text)) = outcome(&rx) else {
        panic!("expected a notice")
    };
    assert_eq!(
        text,
        "plan updated: 2 segments will re-render, waiting for your approval"
    );
    let log = finish(tx, daemon);
    let sent = body(&log, "POST /v1/media/edit-plans/ep_1/revise");
    assert_eq!(sent["changes"], json!([change]));
    assert_eq!(sent["base_plan_hash"], "sha256:abc");
    assert_eq!(sent["approve_diff"], false);
}
