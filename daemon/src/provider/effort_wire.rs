//! Wire application of resolved effort and parallel tool-call policy.

use crate::json::Json;

use super::effort::{EffectiveEffort, ResolvedEffort};
use super::registry::ModelCapabilities;

pub fn apply_to_entries(entries: &mut Vec<(String, Json)>, effort: Option<&EffectiveEffort>) {
    let Some(effort) = effort else {
        return;
    };
    match &effort.value {
        ResolvedEffort::Omit => {
            remove_entry(entries, "reasoning_effort");
            strip_nested_reasoning_effort(entries);
        }
        ResolvedEffort::Int(value) => {
            set_entry(entries, "reasoning_effort", Json::from(u64::from(*value)));
            strip_nested_reasoning_effort(entries);
        }
        ResolvedEffort::OpenAi(value) => {
            set_entry(entries, "reasoning_effort", Json::string(value));
            strip_nested_reasoning_effort(entries);
        }
        ResolvedEffort::OpenRouter(value) => {
            set_nested_effort(entries, value);
        }
        ResolvedEffort::AnthropicBudget(budget) => {
            set_entry(
                entries,
                "thinking",
                Json::object(vec![
                    ("type", Json::string("enabled")),
                    ("budget_tokens", Json::from(*budget)),
                ]),
            );
        }
    }
}

fn set_nested_effort(entries: &mut Vec<(String, Json)>, effort: &str) {
    let mut reasoning = match entries.iter().find(|(key, _)| key == "reasoning") {
        Some((_, Json::Object(existing))) => existing.clone(),
        _ => Vec::new(),
    };
    set_entry(&mut reasoning, "effort", Json::string(effort));
    set_entry(entries, "reasoning", Json::Object(reasoning));
}

fn strip_nested_reasoning_effort(entries: &mut Vec<(String, Json)>) {
    let Some(position) = entries.iter().position(|(key, _)| key == "reasoning") else {
        return;
    };
    let remove = match &mut entries[position].1 {
        Json::Object(fields) => {
            fields.retain(|(key, _)| key != "effort");
            fields.is_empty()
        }
        _ => false,
    };
    if remove {
        entries.remove(position);
    }
}

fn remove_entry(entries: &mut Vec<(String, Json)>, key: &str) {
    entries.retain(|(name, _)| name != key);
}

fn set_entry(entries: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

/// Parallel tool-call request flag policy: only supported endpoints receive
/// `parallel_tool_calls: true`; explicit serialized endpoints receive `false`.
pub fn apply_parallel_policy(entries: &mut Vec<(String, Json)>, capabilities: &ModelCapabilities) {
    let has_tools = entries
        .iter()
        .find(|(key, _)| key == "tools")
        .and_then(|(_, value)| value.as_array())
        .is_some_and(|tools| !tools.is_empty());
    if !has_tools {
        return;
    }
    match capabilities.supports_parallel_tool_calls {
        super::registry::ParallelToolCalls::Supported => {
            set_entry(entries, "parallel_tool_calls", Json::from(true))
        }
        super::registry::ParallelToolCalls::Serialized => {
            set_entry(entries, "parallel_tool_calls", Json::from(false))
        }
        super::registry::ParallelToolCalls::Unknown => remove_entry(entries, "parallel_tool_calls"),
    }
}

/// True when a provider HTTP error specifically rejects parallel tool calls.
pub fn rejects_parallel(status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 422) {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("parallel_tool_calls") || (lower.contains("parallel") && lower.contains("tool"))
}

/// Force a serialized retry body after an endpoint rejects parallel calls.
pub fn serialized_retry(body: &Json) -> Json {
    let Json::Object(mut entries) = body.clone() else {
        return body.clone();
    };
    set_entry(&mut entries, "parallel_tool_calls", Json::from(false));
    Json::Object(entries)
}
