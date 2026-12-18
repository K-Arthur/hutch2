use super::test_support::*;
use super::*;
use std::fs;
use std::sync::atomic::Ordering;

#[test]
fn decision_persisted_before_send_survives_restart_and_delivers_once() {
    let dir = temp_dir();
    let server = MockServer::start();
    let mut send = |item: &OutboxItem| http_decision(&server.base, &dir, item);
    let queued = submit_decision(&dir, intent("hutch-approval-1", "approve_once"), &mut send)
        .expect("submit offline");
    assert!(matches!(queued, SubmitResult::Queued { pending: 1, .. }));
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(store_path(&dir)).expect("outbox")).expect("json");
    let persisted_key = stored["pending"][0]["idempotency_key"]
        .as_str()
        .expect("key")
        .to_string();
    assert!(stored["answered"].as_object().expect("answered").is_empty());
    assert!(server.state.keys.lock().expect("keys").is_empty());

    // App restart: a fresh flush reads the persisted item back from disk.
    server.state.online.store(true, Ordering::SeqCst);
    let report = flush(&dir, &mut send).expect("flush online");
    assert_eq!(report.pending, 0);
    assert_eq!(report.results.len(), 1);
    assert!(matches!(
        report.results[0].outcome,
        SendResult::Delivered(_)
    ));
    let keys = server.state.keys.lock().expect("keys").clone();
    assert_eq!(keys, vec![persisted_key.clone()]);
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(store_path(&dir)).expect("outbox")).expect("json");
    assert!(stored["pending"].as_array().expect("pending").is_empty());
    assert_eq!(
        stored["answered"]["hutch-approval-1"]["outcome"],
        "delivered"
    );

    let mut no_send = |_: &OutboxItem| panic!("answered decision must not be sent again");
    let replay = flush(&dir, &mut no_send).expect("replay flush");
    assert!(replay.results.is_empty());
    let again = submit_decision(
        &dir,
        intent("hutch-approval-1", "approve_once"),
        &mut no_send,
    )
    .expect("replay submit");
    assert!(matches!(again, SubmitResult::AlreadyAnswered(_)));
    assert_eq!(server.state.keys.lock().expect("keys").len(), 1);
    server.stop();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn lost_ack_retries_the_same_key_without_a_second_apply() {
    let dir = temp_dir();
    let server = MockServer::start();
    server.state.online.store(true, Ordering::SeqCst);
    server
        .state
        .drop_response_once
        .store(true, Ordering::SeqCst);
    let mut send = |item: &OutboxItem| http_decision(&server.base, &dir, item);
    let first = submit_decision(&dir, intent("hutch-approval-1", "approve_once"), &mut send)
        .expect("lost ack");
    assert!(matches!(first, SubmitResult::Queued { pending: 1, .. }));
    let report = flush(&dir, &mut send).expect("retry");
    assert_eq!(report.pending, 0);
    assert!(matches!(
        report.results[0].outcome,
        SendResult::Delivered(_)
    ));
    let keys = server.state.keys.lock().expect("keys").clone();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0], keys[1]);
    assert_eq!(server.state.applied.lock().expect("applied").len(), 1);
    server.stop();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn commands_resend_in_submission_order_and_keep_head_on_retry() {
    let dir = temp_dir();
    let (first, second, third) = enqueue_three_commands(&dir);
    assert!(first.seq < second.seq && second.seq < third.seq);
    let keys = [
        &first.idempotency_key,
        &second.idempotency_key,
        &third.idempotency_key,
    ];
    assert!(keys.iter().all(|key| key.len() >= 8));
    assert!(keys[0] != keys[1] && keys[1] != keys[2]);

    let mut attempts = Vec::new();
    let mut offline = |item: &OutboxItem| {
        attempts.push(item.idempotency_key.clone());
        SendResult::Retry {
            reason: "unreachable".into(),
        }
    };
    let report = flush(&dir, &mut offline).expect("offline flush");
    assert!(report.stopped);
    assert_eq!(report.pending, 3);
    assert_eq!(attempts, vec![first.idempotency_key.clone()]);

    let mut order = Vec::new();
    let mut delivered = |item: &OutboxItem| {
        let label = match &item.payload {
            OutboxPayload::Send { prompt, .. } => format!("send:{prompt}"),
            OutboxPayload::Cancel { run_id } => format!("cancel:{run_id}"),
            OutboxPayload::Decision { .. } => "decision".to_string(),
        };
        order.push((label, item.idempotency_key.clone()));
        SendResult::Delivered(serde_json::json!({"ok": true}))
    };
    let report = flush(&dir, &mut delivered).expect("online flush");
    assert_eq!(report.pending, 0);
    assert_eq!(report.results.len(), 3);
    assert_eq!(order[0].0, "send:first");
    assert_eq!(order[1].0, "send:second");
    assert_eq!(order[2].0, "cancel:run-1");
    assert_eq!(order[0].1, first.idempotency_key);
    assert_eq!(order[1].1, second.idempotency_key);
    assert_eq!(order[2].1, third.idempotency_key);
    assert_eq!(pending_count(&dir).expect("pending"), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn permanent_refusal_removes_only_that_item_and_continues() {
    let dir = temp_dir();
    enqueue_command(
        &dir,
        OutboxPayload::Send {
            bot_id: "default".into(),
            prompt: "bad".into(),
        },
    )
    .expect("bad");
    enqueue_command(
        &dir,
        OutboxPayload::Send {
            bot_id: "default".into(),
            prompt: "good".into(),
        },
    )
    .expect("good");
    let mut calls = 0;
    let report = flush(&dir, &mut |item: &OutboxItem| {
        calls += 1;
        match &item.payload {
            OutboxPayload::Send { prompt, .. } if prompt == "bad" => SendResult::Refused {
                status: 400,
                code: "invalid_request".into(),
                message: "bad".into(),
            },
            _ => SendResult::Delivered(serde_json::json!({"ok": true})),
        }
    })
    .expect("flush");
    assert_eq!(calls, 2);
    assert_eq!(report.results.len(), 2);
    assert_eq!(report.pending, 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn duplicate_pending_decisions_and_malformed_files_are_refused() {
    let dir = temp_dir();
    let first = enqueue_decision(&dir, intent("hutch-approval-1", "approve_once")).expect("first");
    let seq = match first {
        EnqueueOutcome::Queued(item) => item.seq,
        other => panic!("unexpected {other:?}"),
    };
    let second = enqueue_decision(&dir, intent("hutch-approval-1", "approve_once")).expect("dup");
    assert!(matches!(second, EnqueueOutcome::AlreadyPending(item) if item.seq == seq));
    let conflict =
        enqueue_decision(&dir, intent("hutch-approval-1", "deny")).expect_err("conflict");
    assert!(conflict.starts_with("decision_replayed:"));
    assert_eq!(pending_count(&dir).expect("pending"), 1);
    fs::write(store_path(&dir), "not json").expect("corrupt");
    let mut no_send = |_: &OutboxItem| panic!("malformed outbox must not send");
    assert!(submit_decision(&dir, intent("hutch-approval-2", "deny"), &mut no_send).is_err());
    assert!(flush(&dir, &mut no_send).is_err());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn retryable_statuses_keep_items_pending() {
    for status in [0, 408, 429, 500, 502, 503] {
        assert!(retryable_status(status), "{status}");
    }
    for status in [200, 400, 401, 403, 404, 409, 410] {
        assert!(!retryable_status(status), "{status}");
    }
}
