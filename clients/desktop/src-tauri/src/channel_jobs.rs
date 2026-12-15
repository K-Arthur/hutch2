use serde_json::{Value, json};

use crate::fixtures::{ChatSummary, ChatView, Message};

pub fn channel_record(detail: &Value) -> Option<&Value> {
    detail
        .get("unmapped")?
        .as_array()?
        .iter()
        .find(|record| {
            record.get("source").and_then(Value::as_str) == Some("hutch:channel")
                && record.get("reason").and_then(Value::as_str) == Some("channel message")
        })?
        .get("raw")
}

pub fn channel_label(channel: &str) -> String {
    match channel {
        "telegram" => "Telegram".to_string(),
        "email" => "Email".to_string(),
        "schedule" => "Schedule".to_string(),
        "trigger" => "Trigger".to_string(),
        "" => "Channel".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

pub fn attach_main_links(view: &mut ChatView, jobs: &[ChatSummary]) {
    if view.summary.kind != "main" {
        return;
    }
    for job in jobs {
        if matches!(job.origin_channel.as_str(), "schedule" | "trigger") {
            continue;
        }
        let already = view
            .messages
            .iter()
            .any(|message| message.kind == "link" && message.job_chat_id == job.id);
        if already {
            continue;
        }
        let label = channel_label(&job.origin_channel);
        view.messages.push(Message {
            kind: "link".to_string(),
            text: format!(
                "I've opened a chat for this from {label}. You can follow it there or in Activity."
            ),
            time: "Just now".to_string(),
            job_chat_id: job.id.clone(),
            ..Message::default()
        });
    }
}

pub fn merge_activity(activity: &mut Value, jobs: &[ChatSummary]) {
    let Some(groups) = activity.get_mut("groups").and_then(Value::as_array_mut) else {
        return;
    };
    for job in jobs {
        let already = groups.iter().any(|group| {
            group
                .get("chats")
                .and_then(Value::as_array)
                .is_some_and(|chats| {
                    chats
                        .iter()
                        .any(|chat| chat.get("id").and_then(Value::as_str) == Some(job.id.as_str()))
                })
        });
        if already {
            continue;
        }
        let (state, label) = activity_state(&job.state);
        let value = serde_json::to_value(job).unwrap_or(Value::Null);
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.get("state").and_then(Value::as_str) == Some(state))
        {
            if let Some(chats) = group.get_mut("chats").and_then(Value::as_array_mut) {
                chats.push(value);
            }
            let count = group.get("count").and_then(Value::as_u64).unwrap_or(0) + 1;
            if let Some(map) = group.as_object_mut() {
                map.insert("count".to_string(), json!(count));
            }
        } else {
            groups.push(json!({
                "state": state,
                "label": label,
                "count": 1,
                "chats": [value],
            }));
        }
    }
    order_groups(groups);
    let headline_text = headline(groups);
    if let Some(map) = activity.as_object_mut() {
        map.insert("headline".to_string(), json!(headline_text));
    }
}

fn order_groups(groups: &mut [Value]) {
    groups.sort_by_key(|group| match group.get("state").and_then(Value::as_str) {
        Some("needs-you") => 0,
        Some("running") => 1,
        Some("failed") => 2,
        Some("finished") => 3,
        _ => 4,
    });
}

fn headline(groups: &[Value]) -> String {
    let count = |state: &str| -> u64 {
        groups
            .iter()
            .find(|group| group.get("state").and_then(Value::as_str) == Some(state))
            .and_then(|group| group.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let mut parts = Vec::new();
    let needs = count("needs-you");
    let running = count("running");
    let failed = count("failed");
    if needs > 0 {
        parts.push(format!("{needs} need you"));
    }
    if running > 0 {
        parts.push(format!("{running} are running"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if parts.is_empty() {
        "All caught up".to_string()
    } else {
        parts.join(", ")
    }
}

fn activity_state(state: &str) -> (&'static str, &'static str) {
    match state {
        "needs-you" => ("needs-you", "Needs you"),
        "running" => ("running", "Running"),
        "failed" => ("failed", "Failed"),
        _ => ("finished", "Finished"),
    }
}
