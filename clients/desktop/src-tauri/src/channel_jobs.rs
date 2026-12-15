use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::fixtures::{Assistant, ChatSummary, ChatView, Message};

const RUN_LIMIT: usize = 100;
const TIMEOUT: Duration = Duration::from_millis(1500);

struct JobRun {
    detail: Value,
    message: String,
}

struct Job {
    id: String,
    channel: String,
    title: String,
    runs: Vec<JobRun>,
}

pub fn summaries(client: Option<&DaemonClient>) -> Vec<ChatSummary> {
    let Some(client) = client else {
        return Vec::new();
    };
    collect(client)
        .iter()
        .map(|job| summary_of(job, &[]))
        .collect()
}

pub fn merge(mut fixture: Vec<ChatSummary>, jobs: Vec<ChatSummary>) -> Vec<ChatSummary> {
    for job in jobs {
        if !fixture.iter().any(|item| item.id == job.id) {
            fixture.push(job);
        }
    }
    fixture
}

pub fn view(client: Option<&DaemonClient>, id: &str, assistants: &[Assistant]) -> Option<ChatView> {
    let client = client?;
    let jobs = collect(client);
    let job = jobs.iter().find(|item| item.id == id)?;
    let summary = summary_of(job, assistants);
    let assistant = assistant_for(assistants, &assistant_id(job));
    let mut messages = Vec::new();
    for run in &job.runs {
        messages.push(user_message(&run.message));
        if let Some(content) = ended_content(&run.detail) {
            messages.push(assistant_message(&content, &assistant.id));
        }
        if run_state(&run.detail) == "waiting_approval" {
            messages.push(Message {
                kind: "record".to_string(),
                text: "Waiting for your approval on the desktop or phone approval surface."
                    .to_string(),
                time: "Just now".to_string(),
                ..Message::default()
            });
        }
    }
    Some(ChatView {
        summary,
        messages,
        assistant,
        opened_from: "main".to_string(),
        needs_you: json!([]),
        status_line: String::new(),
    })
}

pub fn attach_main_links(view: &mut ChatView, jobs: &[ChatSummary]) {
    if view.summary.kind != "main" {
        return;
    }
    for job in jobs {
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
}

fn collect(client: &DaemonClient) -> Vec<Job> {
    let Ok(runs) = client.get(&format!("/v1/runs?limit={RUN_LIMIT}"), TIMEOUT) else {
        return Vec::new();
    };
    let Some(items) = runs.as_array() else {
        return Vec::new();
    };
    let mut jobs: Vec<Job> = Vec::new();
    for item in items {
        let Some(run_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let detail = match client.get(&format!("/v1/runs/{run_id}/detail"), TIMEOUT) {
            Ok(detail) => detail,
            Err(error) => {
                eprintln!("hutch desktop: cannot read {run_id} for channel jobs: {error}");
                continue;
            }
        };
        let Some(fields) = job_fields(&detail) else {
            continue;
        };
        let run = JobRun {
            detail,
            message: fields.message,
        };
        if let Some(job) = jobs.iter_mut().find(|job| job.id == fields.job_id) {
            job.runs.push(run);
        } else {
            jobs.push(Job {
                id: fields.job_id,
                channel: fields.channel,
                title: fields.title,
                runs: vec![run],
            });
        }
    }
    for job in &mut jobs {
        job.runs.reverse();
    }
    jobs.reverse();
    jobs
}

struct JobFields {
    job_id: String,
    channel: String,
    title: String,
    message: String,
}

fn job_fields(detail: &Value) -> Option<JobFields> {
    let raw = channel_record(detail)?;
    let job_id = raw
        .get("job_chat_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if job_id.is_empty() {
        return None;
    }
    let channel = raw
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let message = raw
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            detail
                .get("run")
                .and_then(|run| run.get("prompt"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let title = raw
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| message.chars().take(64).collect());
    Some(JobFields {
        job_id,
        channel,
        title,
        message,
    })
}

fn channel_record(detail: &Value) -> Option<&Value> {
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

fn summary_of(job: &Job, assistants: &[Assistant]) -> ChatSummary {
    let bot_id = assistant_id(job);
    let assistant = assistant_for(assistants, &bot_id);
    let (state, state_word) = job_state(job);
    let label = channel_label(&job.channel);
    let title = if job.title.is_empty() {
        "Channel job".to_string()
    } else {
        job.title.clone()
    };
    ChatSummary {
        id: job.id.clone(),
        title,
        kind: "job".to_string(),
        assistant_id: assistant.id.clone(),
        assistant_name: assistant.name.clone(),
        resident: assistant.resident.clone(),
        state: state.to_string(),
        group: "today".to_string(),
        updated: "Just now".to_string(),
        summary: format!("via {label}"),
        detail: format!("via {label} · {state_word}"),
        cost: job_cost(job),
        elapsed: String::new(),
        href: format!("#/chat/{}", job.id),
        origin_channel: job.channel.clone(),
    }
}

fn assistant_id(job: &Job) -> String {
    job.runs
        .first()
        .and_then(|run| run.detail.get("run"))
        .and_then(|run| run.get("bot_id"))
        .and_then(Value::as_str)
        .unwrap_or("hutch")
        .to_string()
}

fn assistant_for(assistants: &[Assistant], bot_id: &str) -> Assistant {
    if let Some(found) = assistants.iter().find(|item| item.id == bot_id) {
        return found.clone();
    }
    if let Some(found) = assistants.iter().find(|item| item.id == "hutch") {
        return found.clone();
    }
    Assistant {
        id: bot_id.to_string(),
        name: "Hutch".to_string(),
        resident: "capsule".to_string(),
        state: String::new(),
        status: String::new(),
        role: String::new(),
        description: String::new(),
        model: String::new(),
        fallback: String::new(),
    }
}

fn job_state(job: &Job) -> (&'static str, &'static str) {
    let states: Vec<&str> = job.runs.iter().map(|run| run_state(&run.detail)).collect();
    if states.contains(&"waiting_approval") {
        return ("needs-you", "Waiting for approval");
    }
    if states
        .iter()
        .any(|state| matches!(*state, "starting" | "running"))
    {
        return ("running", "Running");
    }
    if states
        .last()
        .is_some_and(|state| matches!(*state, "failed" | "interrupted"))
    {
        return ("failed", "Failed");
    }
    ("finished", "Finished")
}

fn run_state(detail: &Value) -> &str {
    detail
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn job_cost(job: &Job) -> String {
    let mut total = 0.0;
    for run in &job.runs {
        let cost = run.detail.get("run").and_then(|run| run.get("cost"));
        let known = cost
            .and_then(|cost| cost.get("known"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(amount) = cost
            .and_then(|cost| cost.get("amount_usd"))
            .and_then(Value::as_f64)
            .filter(|_| known)
        else {
            return String::new();
        };
        total += amount;
    }
    if job.runs.is_empty() {
        String::new()
    } else {
        format!("${total:.2}")
    }
}

fn ended_content(detail: &Value) -> Option<String> {
    detail
        .get("events")?
        .as_array()?
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.ended"))?
        .get("payload")?
        .get("content")?
        .as_str()
        .map(str::to_string)
        .filter(|content| !content.trim().is_empty())
}

fn user_message(text: &str) -> Message {
    Message {
        kind: "user".to_string(),
        text: text.to_string(),
        time: "Just now".to_string(),
        ..Message::default()
    }
}

fn assistant_message(text: &str, assistant_id: &str) -> Message {
    Message {
        kind: "assistant".to_string(),
        text: text.to_string(),
        time: "Just now".to_string(),
        assistant_id: assistant_id.to_string(),
        ..Message::default()
    }
}

fn channel_label(channel: &str) -> String {
    match channel {
        "telegram" => "Telegram".to_string(),
        "email" => "Email".to_string(),
        "" => "Channel".to_string(),
        other => match other.chars().next() {
            Some(first) => first.to_uppercase().collect::<String>() + &other[first.len_utf8()..],
            None => String::new(),
        },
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
