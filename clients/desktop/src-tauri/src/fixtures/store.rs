use super::activity;
use super::helpers::{classify, file_view, group_rank, is_big_ask, trim_title};
use super::{
    Assistant, AssistantSummary, AssistantView, Chat, ChatSummary, ChatView, FileItem, FileView,
    MemoryItem, Message, Seed, SendResult,
};
use serde_json::{Value, json};

pub struct FixtureStore {
    seed: Seed,
    chats: Vec<Chat>,
    next_chat: u64,
}

impl FixtureStore {
    pub fn load(empty: bool) -> Self {
        let mut seed: Seed = serde_json::from_str(include_str!("../../fixtures/seed.json"))
            .expect("the shell fixture seed is valid JSON");
        if empty {
            seed.files.clear();
            seed.memory.clear();
            seed.routines = json!([]);
            if let Some(cards) = seed.feed.get_mut("cards") {
                *cards = json!([]);
            }
            if let Some(updates) = seed.activity.get_mut("updates") {
                *updates = json!([]);
            }
        }
        let chats = seed.chats.clone();
        Self {
            seed,
            chats,
            next_chat: 0,
        }
    }

    fn assistant(&self, id: &str) -> Option<&Assistant> {
        self.seed.assistants.iter().find(|item| item.id == id)
    }

    fn assistant_name(&self, id: &str) -> String {
        self.assistant(id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| "Hutch".to_string())
    }

    pub(crate) fn summary(&self, chat: &Chat) -> ChatSummary {
        ChatSummary {
            id: chat.id.clone(),
            title: chat.title.clone(),
            kind: chat.kind.clone(),
            assistant_id: chat.assistant_id.clone(),
            assistant_name: self.assistant_name(&chat.assistant_id),
            resident: self
                .assistant(&chat.assistant_id)
                .map(|item| item.resident.clone())
                .unwrap_or_else(|| "capsule".to_string()),
            state: chat.state.clone(),
            group: chat.group.clone(),
            updated: chat.updated.clone(),
            summary: chat.summary.clone(),
            detail: chat.detail.clone(),
            cost: chat.cost.clone(),
            elapsed: chat.elapsed.clone(),
            href: format!("#/chat/{}", chat.id),
            origin_channel: String::new(),
        }
    }

    pub fn public_chats(&self) -> impl Iterator<Item = &Chat> {
        self.chats.iter().filter(|chat| !chat.private)
    }

    pub(crate) fn sorted_public(&self) -> Vec<&Chat> {
        let mut chats: Vec<&Chat> = self.public_chats().collect();
        chats.sort_by(|left, right| {
            group_rank(&left.group)
                .cmp(&group_rank(&right.group))
                .then_with(|| right.updated.cmp(&left.updated))
        });
        chats
    }

    pub fn list_chats(&self) -> Vec<ChatSummary> {
        self.sorted_public()
            .into_iter()
            .map(|chat| self.summary(chat))
            .collect()
    }

    pub fn get_chat(&self, id: &str) -> Option<ChatView> {
        let chat = self
            .chats
            .iter()
            .find(|chat| chat.id == id && !chat.private)?;
        Some(ChatView {
            summary: self.summary(chat),
            messages: chat.messages.clone(),
            assistant: self.assistant(&chat.assistant_id)?.clone(),
            opened_from: chat.opened_from.clone(),
            needs_you: if chat.kind == "main" {
                self.seed.needs_you.clone()
            } else {
                json!([])
            },
            status_line: if chat.kind == "main" {
                self.seed.status_line.clone()
            } else {
                String::new()
            },
            task: json!(null),
        })
    }

    pub fn send_message(&mut self, chat_id: &str, text: &str) -> Result<SendResult, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("The message is empty.".to_string());
        }
        let position = self
            .chats
            .iter()
            .position(|chat| chat.id == chat_id && !chat.private)
            .ok_or_else(|| "That chat is not available.".to_string())?;
        if self.chats[position].kind == "main" && is_big_ask(text) {
            return self.create_job_from_ask(text);
        }
        Ok(self.append_plain_message(position, text))
    }

    fn create_job_from_ask(&mut self, text: &str) -> Result<SendResult, String> {
        if let Some(existing) = self
            .chats
            .iter()
            .find(|chat| !chat.private && chat.source_ask == text)
        {
            return Ok(SendResult {
                chat_id: existing.id.clone(),
                created: None,
            });
        }
        let assistant_id = classify(text);
        let assistant_name = self.assistant_name(&assistant_id);
        let id = self.unique_chat_id(text);
        let chat = Chat {
            id: id.clone(),
            title: trim_title(text, 64),
            kind: "job".to_string(),
            assistant_id,
            state: "running".to_string(),
            private: false,
            group: "today".to_string(),
            updated: "Just now".to_string(),
            summary: "Just started".to_string(),
            detail: "Step 1 of 3 - Getting started".to_string(),
            cost: "$0.00".to_string(),
            elapsed: "0:00".to_string(),
            opened_from: "main".to_string(),
            source_ask: text.to_string(),
            messages: vec![user_message(text)],
        };
        let summary = self.summary(&chat);
        self.chats.push(chat);
        if let Some(main) = self.chats.iter_mut().find(|chat| chat.id == "main") {
            main.updated = "Just now".to_string();
            main.messages.push(user_message(text));
            main.messages.push(Message {
                kind: "link".to_string(),
                text: format!(
                    "I've opened a chat for this with {assistant_name}. You can follow it there or in Activity."
                ),
                time: "Just now".to_string(),
                job_chat_id: id.clone(),
                ..Message::default()
            });
        }
        Ok(SendResult {
            chat_id: id,
            created: Some(summary),
        })
    }

    fn append_plain_message(&mut self, position: usize, text: &str) -> SendResult {
        {
            let chat = &mut self.chats[position];
            chat.updated = "Just now".to_string();
            chat.messages.push(user_message(text));
        }
        let summary = self.summary(&self.chats[position]);
        SendResult {
            chat_id: summary.id.clone(),
            created: None,
        }
    }

    pub fn create_chat(&mut self, assistant_id: &str) -> Result<ChatSummary, String> {
        let assistant = self
            .assistant(assistant_id)
            .ok_or_else(|| "That assistant is not available.".to_string())?
            .clone();
        self.next_chat += 1;
        let id = format!("chat-{}", self.next_chat);
        let title = if assistant_id == "hutch" {
            "New chat".to_string()
        } else {
            format!("Chat with {}", assistant.name)
        };
        let chat = Chat {
            id,
            title,
            kind: "chat".to_string(),
            assistant_id: assistant.id,
            state: "ready".to_string(),
            private: false,
            group: "today".to_string(),
            updated: "Just now".to_string(),
            summary: "New chat".to_string(),
            detail: String::new(),
            cost: "$0.00".to_string(),
            elapsed: "0:00".to_string(),
            opened_from: String::new(),
            source_ask: String::new(),
            messages: Vec::new(),
        };
        let summary = self.summary(&chat);
        self.chats.push(chat);
        Ok(summary)
    }

    pub fn list_assistants(&self) -> Vec<AssistantSummary> {
        self.seed
            .assistants
            .iter()
            .map(|assistant| AssistantSummary {
                id: assistant.id.clone(),
                name: assistant.name.clone(),
                resident: assistant.resident.clone(),
                state: assistant.state.clone(),
                status: assistant.status.clone(),
                role: assistant.role.clone(),
                href: format!("#/assistants/{}", assistant.id),
            })
            .collect()
    }

    pub fn get_assistant(&self, id: &str) -> Option<AssistantView> {
        let assistant = self.assistant(id)?;
        let chats = self
            .sorted_public()
            .into_iter()
            .filter(|chat| chat.assistant_id == id)
            .map(|chat| self.summary(chat))
            .collect();
        Some(AssistantView {
            summary: AssistantSummary {
                id: assistant.id.clone(),
                name: assistant.name.clone(),
                resident: assistant.resident.clone(),
                state: assistant.state.clone(),
                status: assistant.status.clone(),
                role: assistant.role.clone(),
                href: format!("#/assistants/{}", assistant.id),
            },
            description: assistant.description.clone(),
            model: assistant.model.clone(),
            fallback: assistant.fallback.clone(),
            chats,
        })
    }

    pub fn list_activity(&self) -> Value {
        activity::list_activity(self)
    }

    pub fn list_files(&self, filter: &str, query: &str) -> Vec<FileView> {
        let filter = filter.trim().to_lowercase();
        let query = query.trim().to_lowercase();
        self.seed
            .files
            .iter()
            .filter(|file| match filter.as_str() {
                "" | "all" => true,
                "from-you" => file.made_by == "you",
                other => file.filter == other,
            })
            .filter(|file| {
                query.is_empty()
                    || file.name.to_lowercase().contains(&query)
                    || file.summary.to_lowercase().contains(&query)
                    || file.made_by_name.to_lowercase().contains(&query)
                    || file.from_chat_title.to_lowercase().contains(&query)
            })
            .map(file_view)
            .collect()
    }

    pub fn get_file(&self, id: &str) -> Option<FileView> {
        self.seed
            .files
            .iter()
            .find(|file| file.id == id)
            .map(file_view)
    }

    pub fn list_memory(&self) -> &[MemoryItem] {
        &self.seed.memory
    }

    pub fn get_memory(&self, id: &str) -> Option<&MemoryItem> {
        self.seed.memory.iter().find(|item| item.id == id)
    }

    pub fn feed(&self) -> Value {
        self.seed.feed.clone()
    }

    pub fn routines(&self) -> Value {
        self.seed.routines.clone()
    }

    pub fn user(&self) -> Value {
        self.seed.user.clone()
    }

    pub fn spend(&self) -> Value {
        self.seed.spend.clone()
    }

    pub fn needs_you(&self) -> Value {
        self.seed.needs_you.clone()
    }

    pub fn status_line(&self) -> &str {
        &self.seed.status_line
    }

    pub(crate) fn activity_seed(&self) -> &Value {
        &self.seed.activity
    }

    pub fn private_probe(&self) -> Option<(String, String)> {
        self.chats
            .iter()
            .find(|chat| chat.private)
            .map(|chat| (chat.id.clone(), chat.title.clone()))
    }

    pub fn selftest_ask(&self) -> &str {
        &self.seed.selftest_ask
    }

    pub fn public_chat_slice(&self) -> &[Chat] {
        &self.chats
    }

    pub fn assistant_slice(&self) -> &[Assistant] {
        &self.seed.assistants
    }

    pub fn file_slice(&self) -> &[FileItem] {
        &self.seed.files
    }

    fn unique_chat_id(&self, text: &str) -> String {
        let mut slug: Vec<String> = text
            .split_whitespace()
            .map(|word| {
                word.chars()
                    .filter(|character| character.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            })
            .filter(|word| !word.is_empty())
            .take(4)
            .collect();
        if slug.is_empty() {
            slug.push("job".to_string());
        }
        let base = format!("job-{}", slug.join("-"));
        let mut candidate = base.clone();
        let mut index = 2;
        while self.chats.iter().any(|chat| chat.id == candidate) {
            candidate = format!("{base}-{index}");
            index += 1;
        }
        candidate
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
