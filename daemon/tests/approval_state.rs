#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Barrier, mpsc};
use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};
use hutch_daemon::policy::ApprovalState;
use hutch_daemon::policy::queue::{ParkRequest, PolicyQueue};
use hutch_daemon::store::{RunStart, Store, TerminalRun, TerminalState};
use hutch_daemon::supervisor::paths;
use hutch_policy::Money;

use harness::{Harness, TOKEN, create_run, decide, execute, wait_for_approval, wait_for_state};
use support::TestDir;

fn long_poll(port: u16, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .expect("timeout");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

fn park(run_id: &str, id: &str) -> ParkRequest {
    ParkRequest {
        approval_id: id.to_string(),
        run_id: run_id.to_string(),
        session_id: Some("sess-1".to_string()),
        action_class: "write".to_string(),
        action_tool: "write_file".to_string(),
        target_kind: "path".to_string(),
        target_value: "notes/todo.md".to_string(),
        kind: None,
        computer: None,
        command: None,
        summary: "path: notes/todo.md".to_string(),
        summary_truncated: false,
        cost_so_far: Money::hutch(0.0),
        source_approval_id: "source-1".to_string(),
        correlated_tool_call_id: None,
        options: vec!["approve_once".to_string(), "deny".to_string()],
        requested_at: hutch_daemon::time::now_rfc3339(),
        expires_at: "2030-01-01T00:00:00Z".to_string(),
        decision_id: "decision-1".to_string(),
        policy_reason: "park_new_consequential_action".to_string(),
    }
}

fn open_queue(name: &str, run_id: &str) -> (TestDir, Arc<Store>, Arc<PolicyQueue>) {
    let dir = TestDir::new(name);
    let store = Arc::new(
        Store::open(paths::transcript_path(&dir.app_data())).expect("open transcript store"),
    );
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "write the file".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: hutch_daemon::time::now_rfc3339(),
        })
        .expect("start run");
    let queue = Arc::new(PolicyQueue::new(Arc::clone(&store)));
    (dir, store, queue)
}

#[test]
fn parked_run_wakes_on_decision_and_long_poll_returns_when_it_lands() {
    let (raw, summary) = execute("shell", "rm -f disposable.txt");
    let harness = Harness::new("approval-state-wake", "shell", &raw, &summary, 60);
    let run_id = create_run(harness.port, "delete the disposable file", "state-wake-run");
    wait_for_state(harness.port, &run_id, "waiting_approval");
    let approval = wait_for_approval(harness.port);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (sender, receiver) = mpsc::channel();
    let port = harness.port;
    let path = format!("/v1/approvals/{approval_id}?wait_seconds=10");
    let waiter = std::thread::spawn(move || {
        let _ = sender.send(long_poll(port, &path));
    });
    std::thread::sleep(Duration::from_millis(150));
    let started = Instant::now();
    let (status, decided) = decide(
        harness.port,
        &approval_id,
        "state-wake-decision-1",
        "approve_once",
        None,
    );
    assert_eq!(status, 200, "{decided}");
    let (poll_status, body) = receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("long-poll did not return when the decision landed");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(poll_status, 200, "{body}");
    let polled: Json = json::parse(&body).expect("poll json");
    assert_eq!(polled.get("state").and_then(Json::as_str), Some("approved"));
    waiter.join().expect("waiter");
    wait_for_state(harness.port, &run_id, "completed");
    let records = harness.open_store().records().expect("records");
    let decisions = records
        .iter()
        .filter(|record| {
            record.get("type").and_then(Json::as_str) == Some("approval.decided")
                && record
                    .get("payload")
                    .and_then(|payload| payload.get("approval_id"))
                    .and_then(Json::as_str)
                    == Some(approval_id.as_str())
        })
        .count();
    assert_eq!(decisions, 1, "the decision did not land exactly once");
}

#[test]
fn concurrent_decisions_land_exactly_once_and_a_wait_wakes() {
    let (_dir, store, queue) = open_queue("approval-state-once", "run-1");
    let approval = queue.enqueue(park("run-1", "approval-1")).expect("enqueue");
    let shutdown = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let waiting = Arc::clone(&queue);
    let wait_id = approval.id.clone();
    let wait_shutdown = Arc::clone(&shutdown);
    let waiter = std::thread::spawn(move || {
        let _ = sender.send(waiting.wait_for(&wait_id, 30, &wait_shutdown));
    });
    std::thread::sleep(Duration::from_millis(50));
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for (index, decision) in ["approve_once", "deny"].into_iter().enumerate() {
        let queue = Arc::clone(&queue);
        let barrier = Arc::clone(&barrier);
        let id = approval.id.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            queue.decide(&id, decision, &format!("racer-{index}"))
        }));
    }
    let outcomes: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().expect("decider"))
        .collect();
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.is_err()).count(),
        1
    );
    let waited = receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("wait_for did not wake on the decision")
        .expect("wait result");
    assert!(matches!(
        waited.state,
        ApprovalState::Approved | ApprovalState::Denied
    ));
    waiter.join().expect("waiter");
    let decided = store
        .approval(&approval.id, &hutch_daemon::time::now_rfc3339())
        .expect("approval");
    assert_eq!(decided.state, waited.state);
    let decisions = store
        .records()
        .expect("records")
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.decided"))
        .count();
    assert_eq!(
        decisions, 1,
        "the decision record was written more than once"
    );
}

#[test]
fn a_parked_wait_wakes_on_run_end() {
    let (_dir, store, queue) = open_queue("approval-state-end", "run-2");
    let approval = queue.enqueue(park("run-2", "approval-2")).expect("enqueue");
    let shutdown = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let waiting = Arc::clone(&queue);
    let wait_id = approval.id.clone();
    let wait_shutdown = Arc::clone(&shutdown);
    let waiter = std::thread::spawn(move || {
        let _ = sender.send(waiting.wait_for(&wait_id, 30, &wait_shutdown));
    });
    std::thread::sleep(Duration::from_millis(50));
    store
        .end_run(&TerminalRun {
            run_id: "run-2".to_string(),
            state: TerminalState::Completed,
            detail: "finished".to_string(),
            ended_at: hutch_daemon::time::now_rfc3339(),
        })
        .expect("end run");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("wait_for did not wake on run end")
        .expect("wait result");
    assert_eq!(outcome.state, ApprovalState::Withdrawn);
    waiter.join().expect("waiter");
    let withdrawn = store
        .records()
        .expect("records")
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("approval.withdrawn"))
        .count();
    assert_eq!(withdrawn, 1);
}
