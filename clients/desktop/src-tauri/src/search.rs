use crate::fixtures::FixtureStore;
use serde::Serialize;
use serde_json::{Value, json};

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

pub fn search(store: &FixtureStore, query: &str) -> Value {
    let needle = query.trim().to_lowercase();
    let mut chats = Vec::new();
    let mut assistants = Vec::new();
    let mut files = Vec::new();
    let mut memory = Vec::new();
    if !needle.is_empty() {
        chats = search_chats(store, &needle);
        assistants = search_assistants(store, &needle);
        files = search_files(store, &needle);
        memory = search_memory(store, &needle);
    }
    for group in [&mut chats, &mut assistants, &mut files, &mut memory] {
        sort_group(group, &needle);
    }
    let total = chats.len() + assistants.len() + files.len() + memory.len();
    json!({
        "query": query,
        "total": total,
        "groups": [
            {"kind": "chats", "label": "Chats", "results": chats},
            {"kind": "assistants", "label": "Assistants", "results": assistants},
            {"kind": "files", "label": "Files", "results": files},
            {"kind": "memory", "label": "Memory", "results": memory}
        ]
    })
}

fn search_chats(store: &FixtureStore, needle: &str) -> Vec<SearchResult> {
    store
        .public_chat_slice()
        .iter()
        .filter(|chat| !chat.private)
        .filter_map(|chat| {
            let assistant = store
                .assistant_slice()
                .iter()
                .find(|assistant| assistant.id == chat.assistant_id);
            let assistant_name = assistant
                .map(|assistant| assistant.name.as_str())
                .unwrap_or("Hutch");
            let haystack =
                format!("{} {} {}", chat.title, chat.summary, assistant_name).to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            Some(SearchResult {
                id: chat.id.clone(),
                kind: "chat".to_string(),
                title: chat.title.clone(),
                subtitle: if chat.summary.is_empty() {
                    assistant_name.to_string()
                } else {
                    format!("{} · {}", chat.summary, assistant_name)
                },
                href: format!("#/chat/{}", chat.id),
                resident: assistant
                    .map(|assistant| assistant.resident.clone())
                    .unwrap_or_else(|| "capsule".to_string()),
                state: chat.state.clone(),
                bot_id: chat.assistant_id.clone(),
            })
        })
        .collect()
}

fn search_assistants(store: &FixtureStore, needle: &str) -> Vec<SearchResult> {
    store
        .assistant_slice()
        .iter()
        .filter(|assistant| {
            format!(
                "{} {} {}",
                assistant.name, assistant.role, assistant.description
            )
            .to_lowercase()
            .contains(needle)
        })
        .map(|assistant| SearchResult {
            id: assistant.id.clone(),
            kind: "assistant".to_string(),
            title: assistant.name.clone(),
            subtitle: assistant.role.clone(),
            href: format!("#/assistants/{}", assistant.id),
            resident: assistant.resident.clone(),
            state: assistant.status.clone(),
            bot_id: assistant.id.clone(),
        })
        .collect()
}

fn search_files(store: &FixtureStore, needle: &str) -> Vec<SearchResult> {
    store
        .file_slice()
        .iter()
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
            title: file.name.clone(),
            subtitle: format!("Files · {} · {}", file.made_by_name, file.when),
            href: format!("#/files/{}", file.id),
            resident: String::new(),
            state: file.status.clone(),
            bot_id: file.made_by.clone(),
        })
        .collect()
}

fn search_memory(store: &FixtureStore, needle: &str) -> Vec<SearchResult> {
    store
        .list_memory()
        .iter()
        .filter(|item| {
            format!("{} {} {}", item.title, item.subtitle, item.lines.join(" "))
                .to_lowercase()
                .contains(needle)
        })
        .map(|item| SearchResult {
            id: item.id.clone(),
            kind: "memory".to_string(),
            title: item.title.clone(),
            subtitle: item.subtitle.clone(),
            href: format!("#/memory/{}", item.id),
            resident: String::new(),
            state: String::new(),
            bot_id: String::new(),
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

    #[test]
    fn private_chat_never_appears() {
        let store = FixtureStore::load(false);
        let (id, title) = store.private_probe().expect("a private fixture");
        let mut queries = vec![title.clone()];
        queries.extend(title.split_whitespace().map(|word| word.to_string()));
        queries.push("salary".to_string());
        for query in queries {
            let result = search(&store, &query);
            let groups = &result["groups"];
            let text = groups.to_string();
            assert!(!text.contains(&id), "private id leaked for {query}");
            assert!(!text.contains(&title), "private title leaked for {query}");
            for group in groups.as_array().unwrap() {
                for row in group["results"].as_array().unwrap() {
                    assert_ne!(row["id"], json!(id));
                }
            }
        }
    }

    #[test]
    fn public_chats_match() {
        let store = FixtureStore::load(false);
        let result = search(&store, "invoice");
        assert!(result["total"].as_u64().unwrap() > 0);
        let text = result.to_string();
        assert!(text.contains("Q4 invoice follow-ups"));
    }

    #[test]
    fn blank_query_is_empty() {
        let store = FixtureStore::load(false);
        let result = search(&store, "   ");
        assert_eq!(result["total"], json!(0));
        assert_eq!(result["groups"].as_array().unwrap().len(), 4);
    }
}
