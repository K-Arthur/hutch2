use serde_json::Value;

use crate::model::RunDetail;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffItem {
    pub id: String,
    pub label: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub from_chat: String,
    pub to_bot: String,
    pub task: String,
    pub items: Vec<HandoffItem>,
}

pub fn parse_handoff(detail: &RunDetail) -> Option<Handoff> {
    let raw = detail
        .unmapped
        .iter()
        .find(|record| {
            record.get("source").and_then(Value::as_str) == Some("hutch:handoff")
                && record.get("reason").and_then(Value::as_str) == Some("job-chat hand-off")
        })?
        .get("raw")?
        .as_object()?;
    let items = raw
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| HandoffItem {
                    id: text(item, "id"),
                    label: text(item, "label"),
                    content: text(item, "content"),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Handoff {
        from_chat: text_value(raw, "from_chat"),
        to_bot: text_value(raw, "to_bot"),
        task: text_value(raw, "task"),
        items,
    })
}

fn text(item: &Value, key: &str) -> String {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn text_value(map: &serde_json::Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
