use std::collections::BTreeMap;

use serde_json::Value;

use crate::model::{BotView, RunDetail, RunSummary};
use crate::work::handoff::parse_handoff;

pub use crate::work::handoff::{Handoff, HandoffItem};

pub const PRIVATE_LABEL: &str = "Private chat · not saved";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatKind {
    Main,
    Job,
    Private,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub kind: ChatKind,
    pub origin: String,
    pub bot_id: String,
    pub run_ids: Vec<String>,
    pub handoff: Option<Handoff>,
}

impl Chat {
    pub fn is_private(&self) -> bool {
        self.kind == ChatKind::Private
    }
}

struct ChatSeed {
    id: String,
    title: String,
    kind: ChatKind,
    origin: String,
    bot_id: String,
    handoff: Option<Handoff>,
}

pub fn build_chats(
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    bots: &[BotView],
    main_bot_id: &str,
) -> Vec<Chat> {
    let mut chats: Vec<Chat> = Vec::new();
    for run in runs {
        let detail = details.get(&run.id);
        let Some(seed) = seed_for(run, detail, bots, main_bot_id) else {
            continue;
        };
        merge_seed(&mut chats, seed, &run.id);
    }
    chats.sort_by_key(|chat| match chat.kind {
        ChatKind::Main => 0,
        ChatKind::Job => 1,
        ChatKind::Private => 2,
    });
    chats
}

fn merge_seed(chats: &mut Vec<Chat>, seed: ChatSeed, run_id: &str) {
    if let Some(existing) = chats.iter_mut().find(|chat| chat.id == seed.id) {
        if seed.kind != ChatKind::Private && !existing.run_ids.iter().any(|id| id == run_id) {
            existing.run_ids.push(run_id.to_string());
        }
        if existing.handoff.is_none() {
            existing.handoff = seed.handoff;
        }
        return;
    }
    let run_ids = if seed.kind == ChatKind::Private {
        Vec::new()
    } else {
        vec![run_id.to_string()]
    };
    chats.push(Chat {
        id: seed.id,
        title: seed.title,
        kind: seed.kind,
        origin: seed.origin,
        bot_id: seed.bot_id,
        run_ids,
        handoff: seed.handoff,
    });
}

fn seed_for(
    run: &RunSummary,
    detail: Option<&RunDetail>,
    bots: &[BotView],
    main_bot_id: &str,
) -> Option<ChatSeed> {
    let private = run.private || detail.is_some_and(detail_private);
    if private {
        return Some(private_seed(run, detail));
    }
    let detail = detail?;
    if let Some(raw) = channel_raw(detail)
        && let Some(seed) = channel_seed(raw, run)
    {
        return Some(seed);
    }
    if let Some(handoff) = parse_handoff(detail) {
        let title = if handoff.task.trim().is_empty() {
            fallback_title(&run.prompt, "Job chat")
        } else {
            truncate(&handoff.task, 64)
        };
        let bot_id = if handoff.to_bot.trim().is_empty() {
            run.bot_id.clone()
        } else {
            handoff.to_bot.clone()
        };
        return Some(ChatSeed {
            id: format!("job-handoff-{}", run.id),
            title,
            kind: ChatKind::Job,
            origin: "handoff".into(),
            bot_id,
            handoff: Some(handoff),
        });
    }
    if let Some(seed) = origin_seed(detail, run, bots) {
        return Some(seed);
    }
    Some(classify_plain(run, bots, main_bot_id))
}

fn private_seed(run: &RunSummary, detail: Option<&RunDetail>) -> ChatSeed {
    let session = detail
        .and_then(|detail| detail.run.session_id.clone())
        .or_else(|| run.session_id.clone());
    let id = session
        .map(|session| format!("private:{session}"))
        .unwrap_or_else(|| format!("private:{}", run.id));
    ChatSeed {
        id,
        title: PRIVATE_LABEL.to_string(),
        kind: ChatKind::Private,
        origin: "private".into(),
        bot_id: run.bot_id.clone(),
        handoff: None,
    }
}

fn channel_raw(detail: &RunDetail) -> Option<&Value> {
    detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Value::as_str) == Some("hutch:channel")
                && record.get("reason").and_then(Value::as_str) == Some("channel message")
        })?
        .get("raw")
        .filter(|raw| raw.is_object())
}

fn channel_seed(raw: &Value, run: &RunSummary) -> Option<ChatSeed> {
    let job_id = str_field(raw, "job_chat_id");
    if job_id.trim().is_empty() {
        return None;
    }
    let title = nonempty(str_field(raw, "title"))
        .or_else(|| nonempty(str_field(raw, "message")).map(|text| truncate(&text, 64)))
        .unwrap_or_else(|| fallback_title(&run.prompt, "Channel job"));
    let channel = str_field(raw, "channel");
    Some(ChatSeed {
        id: job_id,
        title,
        kind: ChatKind::Job,
        origin: format!("channel:{channel}"),
        bot_id: run.bot_id.clone(),
        handoff: None,
    })
}

fn origin_ref(detail: &RunDetail) -> Option<&str> {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.started"))?
        .get("source")?
        .get("ref")?
        .as_str()
}

fn origin_seed(detail: &RunDetail, run: &RunSummary, bots: &[BotView]) -> Option<ChatSeed> {
    let reference = origin_ref(detail)?;
    let (origin, rest) = if let Some(rest) = reference.strip_prefix("schedule:") {
        ("schedule", rest)
    } else if let Some(rest) = reference.strip_prefix("trigger:") {
        ("trigger", rest)
    } else {
        return None;
    };
    let title = bot_title(&run.bot_id, bots).unwrap_or_else(|| fallback_title(&run.prompt, "Job"));
    Some(ChatSeed {
        id: format!("task-{origin}-{}", sanitize(rest)),
        title,
        kind: ChatKind::Job,
        origin: origin.to_string(),
        bot_id: run.bot_id.clone(),
        handoff: None,
    })
}

fn classify_plain(run: &RunSummary, bots: &[BotView], main_bot_id: &str) -> ChatSeed {
    if run.bot_id == main_bot_id || run.bot_id == "default" || run.bot_id == "hutch" {
        return ChatSeed {
            id: "main".into(),
            title: "Main chat".into(),
            kind: ChatKind::Main,
            origin: "main".into(),
            bot_id: run.bot_id.clone(),
            handoff: None,
        };
    }
    let title = fallback_title(&run.prompt, &bot_name(&run.bot_id, bots));
    ChatSeed {
        id: format!("run:{}", run.id),
        title,
        kind: ChatKind::Job,
        origin: "run".into(),
        bot_id: run.bot_id.clone(),
        handoff: None,
    }
}

pub fn detail_private(detail: &RunDetail) -> bool {
    if detail.run.private {
        return true;
    }
    detail.events.iter().any(|event| {
        event.get("type").and_then(Value::as_str) == Some("run.started")
            && event.pointer("/payload/private").and_then(Value::as_bool) == Some(true)
    })
}

pub fn chat_by_id<'a>(chats: &'a [Chat], id: &str) -> Option<&'a Chat> {
    chats.iter().find(|chat| chat.id == id)
}

pub fn public_chats(chats: &[Chat]) -> Vec<Chat> {
    chats
        .iter()
        .filter(|chat| !chat.is_private())
        .cloned()
        .collect()
}

pub fn runs_in_chat<'a>(chat: &Chat, runs: &'a [RunSummary]) -> Vec<&'a RunSummary> {
    chat.run_ids
        .iter()
        .filter_map(|run_id| runs.iter().find(|run| &run.id == run_id))
        .collect()
}

pub fn chat_snippet(chat: &Chat, details: &BTreeMap<String, RunDetail>) -> String {
    if chat.is_private() {
        return String::new();
    }
    for run_id in &chat.run_ids {
        let Some(detail) = details.get(run_id) else {
            continue;
        };
        let ended = detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Value::as_str) == Some("run.ended"))
            .and_then(|event| event.pointer("/payload/content"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|content| !content.is_empty());
        if let Some(content) = ended {
            return truncate(content.lines().next().unwrap_or(content), 60);
        }
    }
    chat.run_ids
        .iter()
        .filter_map(|run_id| details.get(run_id))
        .map(|detail| detail.run.prompt.trim())
        .find(|prompt| !prompt.is_empty())
        .map(|prompt| truncate(prompt, 60))
        .unwrap_or_default()
}

pub fn sanitize(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches('-').to_string()
}

pub fn truncate(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let characters: Vec<char> = trimmed.chars().collect();
    if characters.len() <= limit {
        return trimmed.to_string();
    }
    let mut title: String = characters
        .into_iter()
        .take(limit.saturating_sub(1))
        .collect();
    title.push('…');
    title
}

fn fallback_title(prompt: &str, fallback: &str) -> String {
    if prompt.trim().is_empty() {
        fallback.to_string()
    } else {
        truncate(prompt, 64)
    }
}

fn bot_name(bot_id: &str, bots: &[BotView]) -> String {
    bots.iter()
        .find(|bot| bot.id == bot_id)
        .map(|bot| bot.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| bot_id.to_string())
}

fn bot_title(bot_id: &str, bots: &[BotView]) -> Option<String> {
    let bot = bots.iter().find(|bot| bot.id == bot_id)?;
    let description = bot.job_description.trim();
    if description.is_empty() {
        nonempty(bot.name.clone())
    } else {
        Some(truncate(description, 64))
    }
}

fn nonempty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
