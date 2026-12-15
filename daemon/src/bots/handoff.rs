use crate::json::Json;
use crate::provider::RunRequest;

use super::config;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatItem {
    pub id: String,
    pub label: String,
    pub content: String,
}

#[derive(Clone, Debug)]
pub struct MainChat {
    pub chat_id: String,
    pub items: Vec<ChatItem>,
}

#[derive(Clone, Debug)]
pub struct HandoffDeclaration {
    pub from_chat: String,
    pub to_bot: String,
    pub task: String,
    pub item_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub from_chat: String,
    pub to_bot: String,
    pub task: String,
    pub items: Vec<ChatItem>,
}

impl Handoff {
    pub fn resolve(main_chat: &MainChat, declaration: &HandoffDeclaration) -> Result<Self, String> {
        if declaration.from_chat.trim().is_empty() {
            return Err("hand-off from_chat must not be empty".to_string());
        }
        if declaration.from_chat != main_chat.chat_id {
            return Err(format!(
                "hand-off from_chat {} does not match chat {}",
                declaration.from_chat, main_chat.chat_id
            ));
        }
        config::validate_bot_id(&declaration.to_bot)?;
        if declaration.task.trim().is_empty() {
            return Err("hand-off task must not be empty".to_string());
        }
        let mut seen = Vec::new();
        let mut items = Vec::new();
        for id in &declaration.item_ids {
            if seen.contains(id) {
                return Err(format!("hand-off declares item {id} twice"));
            }
            seen.push(id.clone());
            let item = main_chat
                .items
                .iter()
                .find(|item| &item.id == id)
                .ok_or_else(|| format!("hand-off declares unknown item {id}"))?;
            items.push(item.clone());
        }
        Ok(Self {
            from_chat: declaration.from_chat.clone(),
            to_bot: declaration.to_bot.clone(),
            task: declaration.task.clone(),
            items,
        })
    }

    pub fn entries(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|item| {
                format!(
                    "[handoff item {}] {}\n{}",
                    item.id, item.label, item.content
                )
            })
            .collect()
    }

    pub fn to_json(&self) -> Json {
        let items = self
            .items
            .iter()
            .map(|item| {
                Json::object(vec![
                    ("id", Json::string(&item.id)),
                    ("label", Json::string(&item.label)),
                    ("content", Json::string(&item.content)),
                ])
            })
            .collect();
        Json::object(vec![
            ("from_chat", Json::string(&self.from_chat)),
            ("to_bot", Json::string(&self.to_bot)),
            ("task", Json::string(&self.task)),
            ("items", Json::Array(items)),
        ])
    }
}

pub fn build_request(
    main_chat: &MainChat,
    declaration: &HandoffDeclaration,
) -> Result<(RunRequest, Handoff), String> {
    let handoff = Handoff::resolve(main_chat, declaration)?;
    let mut request = RunRequest::new(handoff.task.clone());
    request.bot_id = handoff.to_bot.clone();
    request.volatile_context = handoff.entries();
    request.handoff = Some(handoff.clone());
    Ok((request, handoff))
}

pub fn parse_chat(value: &Json) -> Result<MainChat, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "chat file must be an object".to_string())?;
    config::reject_unknown(object, &["chat_id", "items"])?;
    let chat_id = config::required_string(value, "chat_id")?;
    let items_value = value
        .get("items")
        .and_then(Json::as_array)
        .ok_or_else(|| "chat file: items must be an array".to_string())?;
    let mut items = Vec::new();
    for item in items_value {
        let fields = item
            .as_object()
            .ok_or_else(|| "chat item must be an object".to_string())?;
        config::reject_unknown(fields, &["id", "label", "content"])?;
        items.push(ChatItem {
            id: config::required_string(item, "id")?,
            label: config::required_string(item, "label")?,
            content: config::required_string(item, "content")?,
        });
    }
    Ok(MainChat { chat_id, items })
}
