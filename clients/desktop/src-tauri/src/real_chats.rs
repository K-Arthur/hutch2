use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::channel::DaemonClient;
use crate::models::{Assistant, ChatSummary, ChatView};
use crate::{real_bots, real_chats_views, setup, tasks};

pub use real_chats_views::{
    format_utc_date, group_for_epoch, group_for_iso, main_summary, now_secs, short_time, truncate,
};

const TIMEOUT: Duration = Duration::from_secs(3);
static CHAT_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalChat {
    pub id: String,
    pub title: String,
    pub assistant_id: String,
    pub created_at: u64,
    #[serde(default)]
    pub linked_run_ids: Vec<String>,
}

pub fn chats_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("chats.json")
}

pub use crate::real_chats_user::real_user_info;

pub fn load_local_chats(app_data: &Path) -> Vec<LocalChat> {
    fs::read_to_string(chats_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_local_chats(app_data: &Path, chats: &[LocalChat]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(chats)
        .map_err(|error| format!("cannot serialize chats: {error}"))?;
    let result = setup::write_atomic(&chats_path(app_data), &(text + "\n"));
    if result.is_ok() {
        crate::real_chats_cache::invalidate();
    }
    result
}

pub fn create_chat(
    app_data: &Path,
    assistant_id: &str,
    client: Option<&DaemonClient>,
) -> Result<ChatSummary, String> {
    let bots = real_bots::raw_bots(client, app_data);
    let bot = find_bot(&bots, assistant_id)
        .ok_or_else(|| format!("Assistant {assistant_id} is not available."))?;
    let bot_id = bot_str(bot, "id", assistant_id);
    let bot_name = bot_str(bot, "name", &bot_id);
    let resident = real_bots::resident_for_face(bot_str_ref(bot, "face", "capsule"));
    let now = now_secs();
    let seq = CHAT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("local-{now}-{seq}");
    let title = if bot_id == "default" {
        "New chat".to_string()
    } else {
        format!("Chat with {bot_name}")
    };
    let mut chats = load_local_chats(app_data);
    chats.insert(
        0,
        LocalChat {
            id: id.clone(),
            title: title.clone(),
            assistant_id: bot_id.clone(),
            created_at: now,
            linked_run_ids: Vec::new(),
        },
    );
    save_local_chats(app_data, &chats)?;
    Ok(local_summary(
        &id, &title, &bot_id, &bot_name, resident, now,
    ))
}

pub fn local_summary(
    id: &str,
    title: &str,
    bot_id: &str,
    bot_name: &str,
    resident: &str,
    created_at: u64,
) -> ChatSummary {
    ChatSummary {
        id: id.to_string(),
        title: title.to_string(),
        kind: if id.starts_with("local-") {
            "chat"
        } else {
            "job"
        }
        .to_string(),
        assistant_id: bot_id.to_string(),
        assistant_name: bot_name.to_string(),
        resident: resident.to_string(),
        state: "ready".to_string(),
        group: group_for_epoch(created_at),
        updated: "New".to_string(),
        summary: "Ready".to_string(),
        detail: String::new(),
        cost: String::new(),
        elapsed: String::new(),
        href: format!("#/chat/{id}"),
        origin_channel: String::new(),
    }
}

/// Returns the sidebar chat list, sharing one computation for up to the read
/// cache TTL between the boot read and the main-chat route.
pub fn list_chats(client: Option<&DaemonClient>, app_data: &Path) -> Vec<ChatSummary> {
    crate::real_chats_cache::cached(client, app_data, || list_chats_uncached(client, app_data))
}

fn list_chats_uncached(client: Option<&DaemonClient>, app_data: &Path) -> Vec<ChatSummary> {
    let bots = real_bots::raw_bots(client, app_data);
    let main_bot = find_bot(&bots, "default").or_else(|| bots.first());
    let (main_id, main_name, main_res) = match main_bot {
        Some(bot) => (
            bot_str(bot, "id", "default"),
            bot_str(bot, "name", "Hutch"),
            real_bots::resident_for_face(bot_str_ref(bot, "face", "capsule")).to_string(),
        ),
        None => (
            "default".to_string(),
            "Hutch".to_string(),
            "capsule".to_string(),
        ),
    };
    let mut out = vec![main_summary(&main_id, &main_name, &main_res)];
    let mut linked: Vec<String> = load_local_chats(app_data)
        .into_iter()
        .flat_map(|chat| chat.linked_run_ids)
        .collect();
    let assistants: Vec<Assistant> = bots
        .iter()
        .map(|bot| assistant_struct(Some(bot), app_data))
        .collect();
    let tasks = tasks::collect_summaries(client, &assistants, app_data);
    linked.extend(tasks.run_ids.iter().cloned());
    out.extend(tasks.summaries);
    for run in fetch_runs(client) {
        let id = run.get("id").and_then(Value::as_str).unwrap_or("");
        if !is_private_run(&run) && !linked.iter().any(|linked_id| linked_id == id) {
            out.push(run_summary(&run, &bots));
        }
    }
    for local in load_local_chats(app_data) {
        let bot = find_bot(&bots, &local.assistant_id);
        let bname = bot
            .map(|b| bot_str(b, "name", &local.assistant_id))
            .unwrap_or_else(|| "Hutch".to_string());
        let res = bot
            .map(|b| real_bots::resident_for_face(bot_str_ref(b, "face", "capsule")))
            .unwrap_or("capsule");
        out.push(local_summary(
            &local.id,
            &local.title,
            &local.assistant_id,
            &bname,
            res,
            local.created_at,
        ));
    }
    out
}

pub fn get_chat(
    client: Option<&DaemonClient>,
    app_data: &Path,
    chat_id: &str,
) -> Result<ChatView, String> {
    let bots = real_bots::raw_bots(client, app_data);
    if chat_id == "main" {
        return Ok(real_chats_views::main_chat_view(client, app_data, &bots));
    }
    if let Some(local) = load_local_chats(app_data)
        .into_iter()
        .find(|c| c.id == chat_id)
    {
        return Ok(real_chats_views::local_chat_view(
            client, app_data, &local, &bots,
        ));
    }
    if let Some(client) = client
        && let Ok(detail) = client.get_cached(&format!("/v1/runs/{chat_id}/detail"), TIMEOUT)
        && !is_private_run(detail.get("run").unwrap_or(&Value::Null))
    {
        return Ok(real_chats_views::chat_from_run_detail(
            Some(client),
            &detail,
            &bots,
            app_data,
        ));
    }
    let assistants: Vec<Assistant> = bots
        .iter()
        .map(|bot| assistant_struct(Some(bot), app_data))
        .collect();
    tasks::view(client, chat_id, &assistants, app_data)
        .ok_or_else(|| "That chat is not available.".to_string())
}

pub fn link_chat_run(
    app_data: &Path,
    chat_id: &str,
    run_id: &str,
    prompt: &str,
    assistant_id: &str,
    title: &str,
) -> Result<(), String> {
    if chat_id.is_empty() || chat_id == "main" || run_id.is_empty() {
        return Ok(());
    }
    let mut chats = load_local_chats(app_data);
    if let Some(chat) = chats.iter_mut().find(|chat| chat.id == chat_id) {
        if !chat.linked_run_ids.iter().any(|id| id == run_id) {
            chat.linked_run_ids.push(run_id.to_string());
        }
        if chat.title == "New chat" || chat.title.starts_with("Chat with ") {
            chat.title = truncate(prompt, 56);
        }
        if !assistant_id.is_empty() {
            chat.assistant_id = assistant_id.to_string();
        }
        return save_local_chats(app_data, &chats);
    }
    let mut linked = Vec::new();
    if chat_id.starts_with("run-") {
        linked.push(chat_id.to_string());
    }
    linked.push(run_id.to_string());
    let title = if title.trim().is_empty() || title == "New chat" || title.starts_with("Chat with ")
    {
        truncate(prompt, 56)
    } else {
        title.trim().to_string()
    };
    chats.insert(
        0,
        LocalChat {
            id: chat_id.to_string(),
            title,
            assistant_id: assistant_id.to_string(),
            created_at: now_secs(),
            linked_run_ids: linked,
        },
    );
    save_local_chats(app_data, &chats)
}

pub fn run_summary(run: &Value, bots: &[Value]) -> ChatSummary {
    let id = run.get("id").and_then(Value::as_str).unwrap_or("");
    let bot_id = run
        .get("bot_id")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let bot = find_bot(bots, bot_id);
    let assistant_name = bot
        .map(|b| bot_str(b, "name", bot_id))
        .unwrap_or_else(|| bot_id.to_string());
    let resident = bot
        .map(|b| real_bots::resident_for_face(bot_str_ref(b, "face", "capsule")))
        .unwrap_or("capsule");
    let prompt = run.get("prompt").and_then(Value::as_str).unwrap_or("");
    let title = if prompt.trim().is_empty() {
        format!("Run {}", &id[..id.len().min(8)])
    } else {
        truncate(prompt, 56)
    };
    let raw_state = run
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("completed");
    let state = match raw_state {
        "waiting_approval" => "needs-you",
        "running" | "starting" => "running",
        "failed" | "interrupted" => "failed",
        _ => "finished",
    };
    let created = run.get("created_at").and_then(Value::as_str).unwrap_or("");
    ChatSummary {
        id: id.to_string(),
        title,
        kind: "job".to_string(),
        assistant_id: bot_id.to_string(),
        assistant_name,
        resident: resident.to_string(),
        state: state.to_string(),
        group: group_for_iso(created),
        updated: short_time(created),
        summary: raw_state.replace('_', " "),
        detail: raw_state.replace('_', " "),
        cost: String::new(),
        elapsed: String::new(),
        href: format!("#/chat/{id}"),
        origin_channel: String::new(),
    }
}

/// The recent runs, or why they could not be read. An empty list from a failed
/// read looks like "nothing is happening", so screens that report on runs use
/// this one.
pub fn try_fetch_runs(client: Option<&DaemonClient>) -> Result<Vec<Value>, String> {
    let Some(client) = client else {
        return Ok(Vec::new());
    };
    match client.get_cached("/v1/runs?limit=100", TIMEOUT) {
        Ok(Value::Array(runs)) => Ok(runs),
        Ok(_) => {
            Err("The daemon sent the run list in a shape this app does not understand.".to_string())
        }
        Err(error) => Err(format!("The run list could not be read: {error}")),
    }
}

/// Best effort: a failed read gives an empty list. Only for decoration (the
/// sidebar chat list, a chat's own run lookup); reports use `try_fetch_runs`.
pub fn fetch_runs(client: Option<&DaemonClient>) -> Vec<Value> {
    try_fetch_runs(client).unwrap_or_default()
}

pub fn is_private_run(run: &Value) -> bool {
    run.get("private").and_then(Value::as_bool) == Some(true)
}

pub fn assistant_struct(bot: Option<&Value>, app_data: &Path) -> Assistant {
    let Some(bot) = bot else {
        return Assistant {
            id: "default".to_string(),
            name: "Hutch".to_string(),
            resident: "capsule".to_string(),
            state: "idle".to_string(),
            status: "Ready".to_string(),
            role: "Main assistant".to_string(),
            description: String::new(),
            model: real_bots::bot_model_label(&Value::Null, app_data),
            fallback: String::new(),
        };
    };
    let id = bot_str(bot, "id", "default");
    let name = bot_str(bot, "name", &id);
    let face = bot_str_ref(bot, "face", "capsule");
    let role = bot_str(bot, "job_description", "");
    Assistant {
        id,
        name,
        resident: real_bots::resident_for_face(face).to_string(),
        state: "idle".to_string(),
        status: "Ready".to_string(),
        role: role.clone(),
        description: role,
        model: real_bots::bot_model_label(bot, app_data),
        fallback: String::new(),
    }
}

pub fn find_bot<'a>(bots: &'a [Value], id: &str) -> Option<&'a Value> {
    bots.iter()
        .find(|b| b.get("id").and_then(Value::as_str) == Some(id))
        .or_else(|| {
            if id == "hutch" {
                bots.iter()
                    .find(|b| b.get("id").and_then(Value::as_str) == Some("default"))
            } else {
                None
            }
        })
}

fn bot_str(bot: &Value, key: &str, fallback: &str) -> String {
    bot.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn bot_str_ref<'a>(bot: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    bot.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}
