use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{preferences, real_bots, real_chats};

const TIMEOUT: Duration = Duration::from_secs(3);

pub fn list_activity(client: Option<&DaemonClient>, app_data: &Path) -> Result<Value, String> {
    let runs = real_chats::try_fetch_runs(client)?;
    let bots = real_bots::raw_bots(client, app_data);
    let prefs = preferences::load_preferences(app_data).unwrap_or_default();
    let mut needs_you = Vec::new();
    let mut running = Vec::new();
    let mut failed = Vec::new();
    let mut finished = Vec::new();
    let chats = real_chats::list_chats(client, app_data);
    for summary in chats
        .into_iter()
        .filter(|chat| chat.kind != "main" && chat.kind != "chat")
    {
        let value = serde_json::to_value(&summary).unwrap_or(Value::Null);
        match summary.state.as_str() {
            "needs-you" => needs_you.push(value),
            "running" => running.push(value),
            "failed" => failed.push(value),
            _ => finished.push(value),
        }
    }
    let mut groups = Vec::new();
    push_group(&mut groups, "needs-you", "Needs you", needs_you);
    push_group(&mut groups, "running", "Running", running);
    push_group(&mut groups, "failed", "Failed", failed);
    push_group(&mut groups, "finished", "Finished", finished);
    let updates = build_updates(client, &runs, &bots, &prefs.brief);
    let since = prefs
        .brief
        .activity_last_viewed_at
        .as_deref()
        .map(short_hhmm)
        .unwrap_or_else(|| "earlier".to_string());
    let days = now_secs() / 86400;
    let date_label = real_chats::format_utc_date(days);
    Ok(json!({
        "date_label": date_label,
        "headline": headline(&groups),
        "summary": updates_summary(&groups),
        "since": since,
        "groups": groups,
        "updates": updates,
    }))
}

fn push_group(groups: &mut Vec<Value>, state: &str, label: &str, chats: Vec<Value>) {
    if !chats.is_empty() {
        groups.push(json!({
            "state": state,
            "label": label,
            "count": chats.len(),
            "chats": chats,
        }));
    }
}

fn build_updates(
    client: Option<&DaemonClient>,
    runs: &[Value],
    bots: &[Value],
    brief_prefs: &preferences::BriefPrefs,
) -> Vec<Value> {
    let mut updates = Vec::new();
    if let Some(client) = client
        && let Ok(brief) = client.get_cached("/v1/brief", TIMEOUT)
    {
        let summary = brief
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("Morning brief ready.");
        updates.push(json!({
            "id": "brief-latest",
            "kind": "brief",
            "label": "Morning brief",
            "time": brief.get("prepared_at").and_then(Value::as_str).map(short_hhmm).unwrap_or_default(),
            "title": "Morning brief",
            "body": summary,
            "source": "Hutch · from last night's jobs and your watchers",
            "actions": [{ "label": "Read the brief", "href": "#/chat/main" }],
        }));
    }
    for run in runs.iter().take(20) {
        if real_chats::is_private_run(run) {
            continue;
        }
        let state = run.get("state").and_then(Value::as_str).unwrap_or("");
        if matches!(state, "completed" | "failed" | "interrupted" | "cancelled")
            && brief_prefs.show_finished_work
        {
            updates.push(run_update_card(run, bots, state));
        }
    }
    updates
}

fn run_update_card(run: &Value, bots: &[Value], state: &str) -> Value {
    let id = run.get("id").and_then(Value::as_str).unwrap_or("");
    let bot_id = run
        .get("bot_id")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let bot_name = bots
        .iter()
        .find(|b| b.get("id").and_then(Value::as_str) == Some(bot_id))
        .and_then(|b| b.get("name").and_then(Value::as_str))
        .unwrap_or(bot_id);
    let is_fail = matches!(state, "failed" | "interrupted" | "cancelled");
    let prompt = run.get("prompt").and_then(Value::as_str).unwrap_or("Run");
    let title: String = prompt
        .lines()
        .next()
        .unwrap_or(prompt)
        .chars()
        .take(72)
        .collect();
    let time = run
        .get("ended_at")
        .or_else(|| run.get("created_at"))
        .and_then(Value::as_str)
        .map(short_hhmm)
        .unwrap_or_default();
    let mut actions = vec![json!({ "label": "Open", "href": format!("#/chat/{id}") })];
    actions.push(json!({ "label": "Open receipt", "href": format!("#/runs/{id}") }));
    json!({
        "id": format!("upd-{id}"),
        "run_id": id,
        "kind": if is_fail { "failed" } else { "finished" },
        "label": if is_fail { format!("STOPPED · {bot_name}") } else { format!("FINISHED · {bot_name}") },
        "time": time,
        "title": title,
        "body": format!("Run state: {}", state.replace('_', " ")),
        "source": format!("{bot_name} · receipt {id}"),
        "prompt": prompt,
        "bot_id": bot_id,
        "actions": actions,
    })
}

fn headline(groups: &[Value]) -> String {
    let count = |state: &str| -> u64 {
        groups
            .iter()
            .find(|g| g.get("state").and_then(Value::as_str) == Some(state))
            .and_then(|g| g.get("count").and_then(Value::as_u64))
            .unwrap_or(0)
    };
    let mut parts = Vec::new();
    let n = count("needs-you");
    let r = count("running");
    let f = count("failed");
    if n > 0 {
        parts.push(format!("{n} need you"));
    }
    if r > 0 {
        parts.push(format!("{r} are running"));
    }
    if f > 0 {
        parts.push(format!("{f} failed"));
    }
    if parts.is_empty() {
        "All caught up".to_string()
    } else {
        parts.join(", ")
    }
}

fn updates_summary(groups: &[Value]) -> String {
    let count = |state: &str| -> u64 {
        groups
            .iter()
            .find(|g| g.get("state").and_then(Value::as_str) == Some(state))
            .and_then(|g| g.get("count").and_then(Value::as_u64))
            .unwrap_or(0)
    };
    format!(
        "{} need you · {} working",
        count("needs-you"),
        count("running")
    )
}

fn short_hhmm(iso: &str) -> String {
    iso.split('T')
        .nth(1)
        .filter(|s| s.len() >= 5)
        .map(|s| s[..5].to_string())
        .unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "real_activity_tests.rs"]
mod tests;
