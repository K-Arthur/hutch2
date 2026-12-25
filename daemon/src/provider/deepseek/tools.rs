use std::collections::BTreeSet;

use crate::json::{self, Json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCallInfo {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

pub fn parse_reasoning(message: &Json) -> String {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = message.get(key).and_then(Json::as_str)
            && !text.is_empty()
        {
            return text.to_string();
        }
    }
    String::new()
}

pub fn parse_finish_reason(choice: &Json) -> Option<String> {
    choice
        .get("finish_reason")
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub fn parse_tool_calls(message: &Json) -> Vec<ToolCallInfo> {
    let mut calls: Vec<ToolCallInfo> = raw_tool_calls(message)
        .into_iter()
        .filter_map(|item| normalize_call(&item))
        .collect();
    if calls.is_empty()
        && let Some(function) = message.get("function_call")
    {
        calls.push(ToolCallInfo {
            id: message
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            name: function
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            arguments: argument_text(function.get("arguments")),
        });
    }
    normalize_call_ids(&mut calls);
    calls
}

fn raw_tool_calls(message: &Json) -> Vec<Json> {
    let Some(value) = message.get("tool_calls") else {
        return Vec::new();
    };
    match value {
        Json::Array(items) => items.clone(),
        Json::Object(_) => vec![value.clone()],
        Json::String(text) => crate::json::parse(text)
            .map(|parsed| match parsed {
                Json::Array(items) => items,
                Json::Object(_) => vec![parsed],
                _ => Vec::new(),
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn normalize_call(item: &Json) -> Option<ToolCallInfo> {
    if let Json::String(text) = item {
        return crate::json::parse(text)
            .ok()
            .as_ref()
            .and_then(normalize_call);
    }
    if item.get("function").is_some() {
        return Some(ToolCallInfo {
            id: item
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            name: item
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            arguments: argument_text(item.get("function").and_then(|f| f.get("arguments"))),
        });
    }
    let name = item
        .get("name")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    if name.is_empty() {
        return None;
    }
    Some(ToolCallInfo {
        id: item
            .get("id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        arguments: argument_text(item.get("arguments").or_else(|| item.get("input"))),
        name,
    })
}

fn normalize_call_ids(calls: &mut [ToolCallInfo]) {
    let mut seen = BTreeSet::new();
    for (index, call) in calls.iter_mut().enumerate() {
        let base = if call.id.trim().is_empty() {
            format!("call_{}", index + 1)
        } else {
            call.id.clone()
        };
        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while !seen.insert(candidate.clone()) {
            candidate = format!("{base}_{suffix}");
            suffix += 1;
        }
        call.id = candidate;
    }
}

pub fn parse_anthropic_tools(content: &Json) -> Vec<ToolCallInfo> {
    let Some(items) = content.as_array() else {
        return Vec::new();
    };
    let mut calls: Vec<ToolCallInfo> = items
        .iter()
        .filter(|item| item.get("type").and_then(Json::as_str) == Some("tool_use"))
        .map(|item| ToolCallInfo {
            id: item
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            name: item
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            arguments: item
                .get("input")
                .map(Json::to_string)
                .unwrap_or_else(|| "{}".to_string()),
        })
        .collect();
    normalize_call_ids(&mut calls);
    calls
}

pub fn parse_anthropic_reasoning(content: &Json) -> String {
    let Some(items) = content.as_array() else {
        return String::new();
    };
    items
        .iter()
        .filter(|item| item.get("type").and_then(Json::as_str) == Some("thinking"))
        .filter_map(|item| item.get("thinking").and_then(Json::as_str))
        .collect::<String>()
}

fn argument_text(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

pub fn validate_tool_calls(calls: &[ToolCallInfo]) -> bool {
    calls.iter().all(|call| {
        if call.name.trim().is_empty() {
            return false;
        }
        let arguments = call.arguments.trim();
        arguments.is_empty() || json::parse(arguments).is_ok()
    })
}

fn role(message: &Json) -> &str {
    message.get("role").and_then(Json::as_str).unwrap_or("")
}

fn synthetic_result(call: &ToolCallInfo) -> Json {
    Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string(&call.id)),
        ("name", Json::string(&call.name)),
        (
            "content",
            Json::string(
                "{\"error\":\"tool result missing: the call was not answered and is treated as denied or failed by policy\"}",
            ),
        ),
    ])
}

fn push_message_with_results(messages: &[Json], index: usize, out: &mut Vec<Json>) -> usize {
    let message = &messages[index];
    out.push(message.clone());
    let calls = if role(message) == "assistant" {
        parse_tool_calls(message)
    } else {
        Vec::new()
    };
    if calls.is_empty() {
        return index + 1;
    }
    let mut seen = BTreeSet::new();
    let mut next = index + 1;
    while next < messages.len() && role(&messages[next]) == "tool" {
        if let Some(id) = messages[next].get("tool_call_id").and_then(Json::as_str) {
            seen.insert(id.to_string());
        }
        out.push(messages[next].clone());
        next += 1;
    }
    for call in calls {
        if !call.id.is_empty() && !seen.contains(&call.id) {
            let result = synthetic_result(&call);
            seen.insert(call.id);
            out.push(result);
        }
    }
    next
}

/// Ensures every assistant tool call in an outbound DeepSeek conversation has
/// a matching tool result, synthesising a denied/failed result for calls a
/// loop left unanswered. This prevents the provider's HTTP 400 for an
/// incomplete parallel tool-call batch.
pub fn complete_tool_results(body: &Json) -> Json {
    let Some(messages) = body.get("messages").and_then(Json::as_array) else {
        return body.clone();
    };
    let mut out = Vec::with_capacity(messages.len());
    let mut index = 0usize;
    while index < messages.len() {
        index = push_message_with_results(messages, index, &mut out);
    }
    let Json::Object(mut entries) = body.clone() else {
        return body.clone();
    };
    if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "messages") {
        entry.1 = Json::Array(out);
    } else {
        entries.push(("messages".to_string(), Json::Array(out)));
    }
    Json::Object(entries)
}
