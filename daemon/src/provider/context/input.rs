use crate::json::Json;

use super::CondenseInput;
use super::layer_one::Layout;

pub(super) fn make_input(
    messages: &[Json],
    layout: &Layout,
    source_messages: Vec<Json>,
) -> CondenseInput {
    let goal = goal_text(messages, layout);
    let approvals = layout
        .approval
        .iter()
        .enumerate()
        .filter(|(_, marked)| **marked)
        .map(|(index, _)| message_text(&messages[index]))
        .collect();
    CondenseInput {
        goal,
        approvals,
        source_messages,
    }
}

fn goal_text(messages: &[Json], layout: &Layout) -> String {
    messages[..layout.head_end]
        .iter()
        .find(|message| message.get("role").and_then(Json::as_str) != Some("system"))
        .map(message_text)
        .unwrap_or_default()
}

pub(super) fn message_text(message: &Json) -> String {
    match message.get("content") {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|item| item.get("text").and_then(Json::as_str))
            .collect::<Vec<_>>()
            .join(""),
        Some(other) => other.to_string(),
        None => message.to_string(),
    }
}
