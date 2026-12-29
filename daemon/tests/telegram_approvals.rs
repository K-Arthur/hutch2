//! Real worker integration tests for Telegram inline approvals.
//!
//! These run the actual channel worker, policy queue, supervisor and ACP
//! permission path against a loopback Bot API protocol server. Live Telegram
//! delivery is not exercised here; see docs/approvals.md for prerequisites.

#[path = "support/mod.rs"]
mod support;

mod telegram_approvals_support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use hutch_daemon::json::{self, Json};

use telegram_approvals_support::{CHANNEL_TOKEN, Harness, PAIRED_CHAT, PAIRED_USER, wait_until};

const TIMEOUT: Duration = Duration::from_secs(15);
static REQUEST_KEY: AtomicU64 = AtomicU64::new(1);

fn api(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let key = format!(
        "telegram-test-key-{:016}",
        REQUEST_KEY.fetch_add(1, Ordering::SeqCst)
    );
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {CHANNEL_TOKEN}\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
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

fn create_run(port: u16) -> String {
    create_run_for(port, "default")
}

fn create_run_for(port: u16, bot_id: &str) -> String {
    let body = format!(r#"{{"prompt":"write notes","bot_id":"{bot_id}"}}"#);
    let (status, response) = api(port, "POST", "/v1/runs", &body);
    assert_eq!(status, 201, "{response}");
    json::parse(&response)
        .expect("json")
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string()
}

fn pending_approval(port: u16, run_id: &str) -> Option<Json> {
    let (status, body) = api(port, "GET", "/v1/approvals?state=pending", "");
    if status != 200 {
        return None;
    }
    json::parse(&body)
        .ok()?
        .as_array()?
        .iter()
        .find_map(|item| {
            (item.get("run_id").and_then(Json::as_str) == Some(run_id)).then(|| item.clone())
        })
}

fn approval_state(port: u16, approval_id: &str) -> String {
    let (status, body) = api(port, "GET", &format!("/v1/approvals/{approval_id}"), "");
    assert_eq!(status, 200, "{body}");
    json::parse(&body)
        .ok()
        .and_then(|value| {
            value
                .get("state")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn run_state(port: u16, run_id: &str) -> String {
    let (status, body) = api(port, "GET", &format!("/v1/runs/{run_id}"), "");
    assert_eq!(status, 200, "{body}");
    json::parse(&body)
        .ok()
        .and_then(|value| {
            value
                .get("state")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn wait_pending(harness: &Harness, run_id: &str) -> Json {
    let port = harness.port;
    let mut found = None;
    assert!(
        wait_until(TIMEOUT, || {
            found = pending_approval(port, run_id);
            found.is_some()
        }),
        "no pending approval for {run_id}: run={} approvals={} sent={} answers={}",
        run_state(port, run_id),
        api(port, "GET", "/v1/approvals", "").1,
        harness.telegram.sent_messages().len(),
        harness.telegram.answers().len()
    );
    found.expect("pending")
}

fn wait_prompts(harness: &Harness, count: usize) -> Vec<Json> {
    let mut prompts = Vec::new();
    assert!(
        wait_until(TIMEOUT, || {
            prompts = harness.telegram.prompts();
            prompts.len() >= count
        }),
        "expected {count} Telegram prompts, got {}",
        harness.telegram.prompts().len()
    );
    prompts
}

fn buttons(prompt: &Json) -> Vec<(String, String)> {
    let rows = prompt
        .get("reply_markup")
        .and_then(|markup| markup.get("inline_keyboard"))
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| row.as_array().map(<[Json]>::to_vec))
        .flatten()
        .map(|button| {
            (
                button
                    .get("text")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
                button
                    .get("callback_data")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect()
}

fn wait_answer(harness: &Harness, count: usize) -> Vec<Json> {
    let mut answers = Vec::new();
    assert!(
        wait_until(TIMEOUT, || {
            answers = harness.telegram.answers();
            answers.len() >= count
        }),
        "expected {count} callback answers, got {}",
        harness.telegram.answers().len()
    );
    answers
}

fn wait_edit_text(harness: &Harness, needle: &str, timeout: Duration) -> Json {
    let mut found = None;
    assert!(
        wait_until(timeout, || {
            found = harness.telegram.edits().into_iter().find(|edit| {
                edit.get("text")
                    .and_then(Json::as_str)
                    .is_some_and(|text| text.contains(needle))
            });
            found.is_some()
        }),
        "no prompt edit contained {needle:?}: {:?}",
        harness.telegram.edits()
    );
    found.expect("edit")
}

fn records_of(harness: &Harness, run_id: &str, kind: &str) -> usize {
    harness
        .open_store()
        .records()
        .expect("records")
        .into_iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some(kind)
        })
        .count()
}

#[path = "telegram_approvals/approve.rs"]
mod approve;
#[path = "telegram_approvals/concurrent.rs"]
mod concurrent;
#[path = "telegram_approvals/deny_cancel.rs"]
mod deny_cancel;
#[path = "telegram_approvals/expiry.rs"]
mod expiry;
#[path = "telegram_approvals/restart.rs"]
mod restart;
