mod details;
mod permission;
pub mod records;
pub mod schedule;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::channel_jobs::channel_label;
use crate::fixtures::{Assistant, ChatSummary, ChatView, Message};

const RUN_LIMIT: usize = 100;
const TIMEOUT: Duration = Duration::from_millis(1500);

struct TaskRun {
    detail: Value,
    message: String,
}

struct Task {
    id: String,
    origin: String,
    channel: String,
    title: String,
    bot_id: String,
    runs: Vec<TaskRun>,
}

struct Collected {
    tasks: Vec<Task>,
    bots: BTreeMap<String, Value>,
}

pub fn summaries(client: Option<&DaemonClient>, assistants: &[Assistant]) -> Vec<ChatSummary> {
    let Some(client) = client else {
        return Vec::new();
    };
    let collected = collect(client);
    collected
        .tasks
        .iter()
        .map(|task| summary_of(task, assistants, &collected.bots))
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

pub fn view(
    client: Option<&DaemonClient>,
    id: &str,
    assistants: &[Assistant],
    app_data: &Path,
) -> Option<ChatView> {
    let client = client?;
    let collected = collect(client);
    let task = collected.tasks.iter().find(|item| item.id == id)?;
    let summary = summary_of(task, assistants, &collected.bots);
    let assistant = assistant_for(assistants, &collected.bots, &task.bot_id);
    let details: Vec<Value> = task.runs.iter().map(|run| run.detail.clone()).collect();
    let mut messages = Vec::new();
    for run in &task.runs {
        messages.push(user_message(&run.message));
        if let Some(content) = records::ended_content(&run.detail) {
            messages.push(assistant_message(&content, &assistant.id));
        }
        if records::run_state(&run.detail) == "waiting_approval" {
            messages.push(Message {
                kind: "record".to_string(),
                text: "Waiting for your approval in the chat or the approvals inbox.".to_string(),
                time: "Just now".to_string(),
                ..Message::default()
            });
        }
    }
    let task_json = details::build(
        &task.origin,
        &task.bot_id,
        &details,
        app_data,
        Some(client),
        &collected.bots,
    );
    Some(ChatView {
        summary,
        messages,
        assistant,
        opened_from: "main".to_string(),
        needs_you: json!([]),
        status_line: String::new(),
        task: task_json,
    })
}

fn collect(client: &DaemonClient) -> Collected {
    let bots = fetch_bots(client);
    let Ok(runs) = client.get(&format!("/v1/runs?limit={RUN_LIMIT}"), TIMEOUT) else {
        return Collected {
            tasks: Vec::new(),
            bots,
        };
    };
    let Some(items) = runs.as_array() else {
        return Collected {
            tasks: Vec::new(),
            bots,
        };
    };
    let mut tasks: Vec<Task> = Vec::new();
    for item in items {
        let Some(run_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let detail = match client.get(&format!("/v1/runs/{run_id}/detail"), TIMEOUT) {
            Ok(detail) => detail,
            Err(error) => {
                eprintln!("hutch desktop: cannot read {run_id} for tasks: {error}");
                continue;
            }
        };
        let Some(fields) = records::task_fields(&detail, &bots) else {
            continue;
        };
        let run = TaskRun {
            detail,
            message: fields.message,
        };
        if let Some(task) = tasks.iter_mut().find(|task| task.id == fields.id) {
            task.runs.push(run);
        } else {
            tasks.push(Task {
                id: fields.id,
                origin: fields.origin,
                channel: fields.channel,
                title: fields.title,
                bot_id: fields.bot_id,
                runs: vec![run],
            });
        }
    }
    for task in &mut tasks {
        task.runs.reverse();
    }
    tasks.reverse();
    Collected { tasks, bots }
}

fn fetch_bots(client: &DaemonClient) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    let Ok(value) = client.get("/v1/bots", TIMEOUT) else {
        return map;
    };
    let Some(items) = value.as_array() else {
        return map;
    };
    for item in items {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            map.insert(id.to_string(), item.clone());
        }
    }
    map
}

fn summary_of(
    task: &Task,
    assistants: &[Assistant],
    bots: &BTreeMap<String, Value>,
) -> ChatSummary {
    let assistant = assistant_for(assistants, bots, &task.bot_id);
    let refs: Vec<&Value> = task.runs.iter().map(|run| &run.detail).collect();
    let (state, state_word) = records::task_state(&refs);
    let summary = match task.origin.as_str() {
        "channel" => format!("via {}", channel_label(&task.channel)),
        "schedule" => "Scheduled task".to_string(),
        _ => "Triggered task".to_string(),
    };
    let detail = task_detail_line(task, state_word);
    ChatSummary {
        id: task.id.clone(),
        title: if task.title.is_empty() {
            "Channel job".to_string()
        } else {
            task.title.clone()
        },
        kind: "job".to_string(),
        assistant_id: assistant.id.clone(),
        assistant_name: assistant.name.clone(),
        resident: assistant.resident.clone(),
        state: state.to_string(),
        group: "today".to_string(),
        updated: "Just now".to_string(),
        summary,
        detail,
        cost: records::task_cost(&refs),
        elapsed: String::new(),
        href: format!("#/chat/{}", task.id),
        origin_channel: task.channel.clone(),
    }
}

fn task_detail_line(task: &Task, state_word: &str) -> String {
    if task.origin == "channel" {
        return format!("via {} · {state_word}", channel_label(&task.channel));
    }
    let schedule_text = task
        .runs
        .iter()
        .rev()
        .find_map(|run| records::schedule_record(&run.detail))
        .and_then(|raw| {
            let schedule = raw.get("schedule")?;
            let expression = schedule.get("expression").and_then(Value::as_str)?;
            let timezone = schedule.get("timezone").and_then(Value::as_str)?;
            Some(schedule::describe(expression, timezone))
        });
    match schedule_text {
        Some(text) => format!("{text} · {state_word}"),
        None => format!("Triggered task · {state_word}"),
    }
}

fn assistant_for(
    assistants: &[Assistant],
    bots: &BTreeMap<String, Value>,
    bot_id: &str,
) -> Assistant {
    if let Some(found) = assistants.iter().find(|item| item.id == bot_id) {
        return found.clone();
    }
    if let Some(bot) = bots.get(bot_id) {
        let name = bot
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or(bot_id);
        let face = bot
            .get("face")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("capsule");
        return Assistant {
            id: bot_id.to_string(),
            name: name.to_string(),
            resident: face.to_string(),
            state: String::new(),
            status: String::new(),
            role: String::new(),
            description: String::new(),
            model: String::new(),
            fallback: String::new(),
        };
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

pub fn chat_identity(detail: &Value, bots: &BTreeMap<String, Value>) -> Option<(String, String)> {
    records::task_fields(detail, bots).map(|fields| (fields.id, fields.title))
}

pub fn bot_map(client: Option<&DaemonClient>) -> BTreeMap<String, Value> {
    client.map(fetch_bots).unwrap_or_default()
}
