use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::models::{ChatView, Message};
use crate::{real_chats, tasks};

const TIMEOUT: Duration = Duration::from_secs(3);

pub fn main_chat_view(client: Option<&DaemonClient>, app_data: &Path, bots: &[Value]) -> ChatView {
    let main_bot = real_chats::find_bot(bots, "default").or_else(|| bots.first());
    let assistant = real_chats::assistant_struct(main_bot, app_data);
    let runs: Vec<Value> = real_chats::fetch_runs(client)
        .into_iter()
        .filter(|run| !real_chats::is_private_run(run))
        .collect();
    let mut messages = Vec::new();
    for run in runs.iter().take(6) {
        let id = run.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        messages.push(Message {
            kind: "link".to_string(),
            text: String::new(),
            time: real_chats::short_time(
                run.get("created_at").and_then(Value::as_str).unwrap_or(""),
            ),
            assistant_id: assistant.id.clone(),
            job_chat_id: id.to_string(),
        });
    }
    let needs_you = pending_approvals(client);
    let status_line = format!("{} recorded runs", runs.len());
    ChatView {
        summary: real_chats::main_summary(&assistant.id, &assistant.name, &assistant.resident),
        messages,
        assistant,
        opened_from: String::new(),
        needs_you,
        status_line,
        task: Value::Null,
    }
}

pub fn chat_from_run_detail(detail: &Value, bots: &[Value], app_data: &Path) -> ChatView {
    let run = detail.get("run").unwrap_or(&Value::Null);
    let run_id = run.get("id").and_then(Value::as_str).unwrap_or("run");
    let bot_id = tasks::records::bot_id(detail);
    let assistant = real_chats::assistant_struct(real_chats::find_bot(bots, &bot_id), app_data);
    let mut summary = real_chats::run_summary(run, bots);
    summary.kind = "job".to_string();
    let prompt = tasks::records::prompt(detail);
    if !prompt.is_empty() && summary.title.starts_with("Run ") {
        summary.title = real_chats::truncate(&prompt, 56);
    }
    let mut messages = Vec::new();
    if !prompt.is_empty() {
        messages.push(Message {
            kind: "user".to_string(),
            text: prompt,
            time: real_chats::short_time(
                run.get("created_at").and_then(Value::as_str).unwrap_or(""),
            ),
            ..Message::default()
        });
    }
    if let Some(reply) = tasks::records::ended_content(detail) {
        messages.push(Message {
            kind: "assistant".to_string(),
            text: reply,
            time: real_chats::short_time(run.get("ended_at").and_then(Value::as_str).unwrap_or("")),
            assistant_id: assistant.id.clone(),
            ..Message::default()
        });
    }
    if run.get("state").and_then(Value::as_str) == Some("cancelled") {
        messages.push(Message {
            kind: "record".to_string(),
            text: "You stopped this run. Nothing after that point ran.".to_string(),
            time: real_chats::short_time(run.get("ended_at").and_then(Value::as_str).unwrap_or("")),
            ..Message::default()
        });
    }
    let task_meta = json!({
        "run_id": run_id,
        "origin": "chat",
        "detail": detail,
    });
    ChatView {
        summary,
        messages,
        assistant,
        opened_from: "main".to_string(),
        needs_you: json!([]),
        status_line: String::new(),
        task: task_meta,
    }
}

fn pending_approvals(client: Option<&DaemonClient>) -> Value {
    let Some(client) = client else {
        return json!([]);
    };
    let Ok(Value::Array(items)) = client.get("/v1/approvals?state=pending", TIMEOUT) else {
        return json!([]);
    };
    let mapped: Vec<Value> = items
        .into_iter()
        .map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("");
            let run_id = item.get("run_id").and_then(Value::as_str).unwrap_or("");
            let title = item
                .get("summary")
                .or_else(|| item.get("tool"))
                .and_then(Value::as_str)
                .unwrap_or("Approval waiting");
            let class = item
                .get("action_class")
                .and_then(Value::as_str)
                .unwrap_or("action");
            json!({
                "id": id,
                "title": title,
                "subtitle": format!("{class} · waiting for your review"),
                "chat_id": run_id,
            })
        })
        .collect();
    Value::Array(mapped)
}

pub fn truncate(text: &str, limit: usize) -> String {
    let clean = text.lines().next().unwrap_or(text).trim();
    if clean.chars().count() <= limit {
        clean.to_string()
    } else {
        format!("{}…", clean.chars().take(limit - 1).collect::<String>())
    }
}

pub fn short_time(iso: &str) -> String {
    if let Some(rest) = iso.split('T').nth(1)
        && rest.len() >= 5
    {
        return rest[..5].to_string();
    }
    String::new()
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn group_for_epoch(ts: u64) -> String {
    let day = now_secs() / 86400;
    let target = ts / 86400;
    if target >= day {
        "today".to_string()
    } else if target + 1 == day {
        "yesterday".to_string()
    } else {
        "earlier".to_string()
    }
}

pub fn group_for_iso(iso: &str) -> String {
    if iso.is_empty() {
        return "today".to_string();
    }
    let today_days = now_secs() / 86400;
    let today_str = format_utc_date(today_days);
    let yesterday_str = format_utc_date(today_days.saturating_sub(1));
    let date_part = iso.split('T').next().unwrap_or("");
    if date_part == today_str {
        "today".to_string()
    } else if date_part == yesterday_str {
        "yesterday".to_string()
    } else {
        "earlier".to_string()
    }
}

pub fn format_utc_date(days_since_epoch: u64) -> String {
    let z = days_since_epoch as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}
