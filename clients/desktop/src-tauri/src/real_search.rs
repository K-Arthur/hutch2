use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use crate::attachments;
use crate::channel::DaemonClient;
use crate::deliverables;
use crate::{real_bots, real_chats, real_memory};

#[derive(Debug, Clone, Serialize)]
struct SearchResult {
    id: String,
    kind: String,
    title: String,
    subtitle: String,
    href: String,
    resident: String,
    state: String,
    bot_id: String,
}

pub fn search(client: Option<&DaemonClient>, app_data: &Path, query: &str) -> Value {
    let needle = query.trim().to_lowercase();
    let mut chats = Vec::new();
    let mut assistants = Vec::new();
    let mut files = Vec::new();
    let mut memory = Vec::new();
    if !needle.is_empty() {
        let bots = real_bots::raw_bots(client, app_data);
        chats = search_chats(client, app_data, &needle);
        assistants = search_assistants(&bots, &needle);
        files = search_files(client, app_data, &needle);
        memory = search_memory(app_data, &bots, &needle);
    }
    for group in [&mut chats, &mut assistants, &mut files, &mut memory] {
        sort_group(group, &needle);
    }
    let total = chats.len() + assistants.len() + files.len() + memory.len();
    json!({
        "query": query,
        "total": total,
        "groups": [
            { "kind": "chats", "label": "Chats", "results": chats },
            { "kind": "assistants", "label": "Assistants", "results": assistants },
            { "kind": "files", "label": "Files", "results": files },
            { "kind": "memory", "label": "Memory", "results": memory }
        ]
    })
}

fn search_chats(client: Option<&DaemonClient>, app_data: &Path, needle: &str) -> Vec<SearchResult> {
    real_chats::list_chats(client, app_data)
        .into_iter()
        .filter(|chat| chat.id != "private" && !chat.href.contains("private"))
        .filter(|chat| {
            format!("{} {} {}", chat.title, chat.summary, chat.assistant_name)
                .to_lowercase()
                .contains(needle)
        })
        .map(|chat| SearchResult {
            id: chat.id,
            kind: "chat".to_string(),
            title: chat.title,
            subtitle: format!("{} · {}", chat.summary, chat.assistant_name),
            href: chat.href,
            resident: chat.resident,
            state: chat.state,
            bot_id: chat.assistant_id,
        })
        .collect()
}

fn search_assistants(bots: &[Value], needle: &str) -> Vec<SearchResult> {
    bots.iter()
        .filter(|bot| !real_bots::is_routine_bot(bot))
        .filter_map(|bot| {
            let id = bot.get("id").and_then(Value::as_str)?;
            let name = bot.get("name").and_then(Value::as_str).unwrap_or(id);
            let role = bot
                .get("job_description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let face = bot.get("face").and_then(Value::as_str).unwrap_or("capsule");
            if !format!("{id} {name} {role}")
                .to_lowercase()
                .contains(needle)
            {
                return None;
            }
            Some(SearchResult {
                id: id.to_string(),
                kind: "assistant".to_string(),
                title: name.to_string(),
                subtitle: role.to_string(),
                href: format!("#/assistants/{id}"),
                resident: real_bots::resident_for_face(face).to_string(),
                state: "Ready".to_string(),
                bot_id: id.to_string(),
            })
        })
        .collect()
}

fn search_files(client: Option<&DaemonClient>, app_data: &Path, needle: &str) -> Vec<SearchResult> {
    let mut items = attachments::list(app_data).unwrap_or_default();
    items.extend(deliverables::sync(client, app_data));
    items
        .into_iter()
        .filter(|file| {
            format!(
                "{} {} {} {}",
                file.name, file.summary, file.made_by_name, file.from_chat_title
            )
            .to_lowercase()
            .contains(needle)
        })
        .map(|file| SearchResult {
            id: file.id.clone(),
            kind: "file".to_string(),
            title: file.name,
            subtitle: format!("Files · {} · {}", file.made_by_name, file.when),
            href: format!("#/files/{}", file.id),
            resident: String::new(),
            state: file.status,
            bot_id: file.made_by,
        })
        .collect()
}

fn search_memory(app_data: &Path, bots: &[Value], needle: &str) -> Vec<SearchResult> {
    let bot_ids: Vec<String> = bots
        .iter()
        .filter_map(|b| b.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    real_memory::list_memory_items(app_data, &bot_ids)
        .into_iter()
        .filter(|item| item.get("exists").and_then(Value::as_bool) == Some(true))
        .filter(|item| {
            let title = item.get("title").and_then(Value::as_str).unwrap_or("");
            let subtitle = item.get("subtitle").and_then(Value::as_str).unwrap_or("");
            let content = item.get("content").and_then(Value::as_str).unwrap_or("");
            format!("{title} {subtitle} {content}")
                .to_lowercase()
                .contains(needle)
        })
        .filter_map(|item| {
            let id = item.get("id").and_then(Value::as_str)?.to_string();
            let title = item.get("title").and_then(Value::as_str)?.to_string();
            let subtitle = item
                .get("subtitle")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(SearchResult {
                id: id.clone(),
                kind: "memory".to_string(),
                title,
                subtitle,
                href: format!("#/memory/{id}"),
                resident: String::new(),
                state: String::new(),
                bot_id: String::new(),
            })
        })
        .collect()
}

fn sort_group(group: &mut [SearchResult], needle: &str) {
    group.sort_by(|left, right| {
        rank(&left.title, needle)
            .cmp(&rank(&right.title, needle))
            .then_with(|| left.title.cmp(&right.title))
    });
}

fn rank(title: &str, needle: &str) -> u8 {
    let title = title.to_lowercase();
    if title == needle {
        0
    } else if title.contains(needle) {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn searches_real_memory_and_bots_without_fixture_leakage() {
        let dir = std::env::temp_dir().join(format!("hutch-rsearch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        real_memory::save_memory(&dir, "about-you", "Name: Kevin\nPrefers concise replies.\n")
            .expect("save");
        let kevin = search(None, &dir, "Kevin");
        assert!(kevin["total"].as_u64().unwrap() >= 1);
        let sam = search(None, &dir, "Dana Okafor");
        assert_eq!(sam["total"], json!(0));
        let _ = fs::remove_dir_all(&dir);
    }
}
