use crate::json::Json;
use crate::provider::capability::ResponsesApi;
use crate::provider::multimodal;
use crate::provider::registry::ParallelToolCalls;

use super::chain::{ChainChoice, ChainStore};

pub struct Prepared {
    pub body: Json,
    pub messages: Vec<Json>,
    pub store: bool,
    pub previous_response_id: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    body: &Json,
    model: &str,
    chain: &ChainStore,
    run_id: &str,
    api: &ResponsesApi,
    allow_store: bool,
    stream: bool,
    max_tokens: u32,
    effort: Option<&str>,
) -> Result<Prepared, String> {
    build_with_parallel(
        body,
        model,
        chain,
        run_id,
        api,
        allow_store,
        stream,
        max_tokens,
        effort,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_with_parallel(
    body: &Json,
    model: &str,
    chain: &ChainStore,
    run_id: &str,
    api: &ResponsesApi,
    allow_store: bool,
    stream: bool,
    max_tokens: u32,
    effort: Option<&str>,
    parallel: Option<ParallelToolCalls>,
) -> Result<Prepared, String> {
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .ok_or_else(|| "proxied request body has no messages array".to_string())?
        .to_vec();
    let instructions = instructions(&messages);
    let choice = chain.choose(run_id, model, &messages, api, allow_store);
    let (previous_response_id, input_items) = input_for(&messages, &choice)?;
    let mut entries = vec![
        ("model".to_string(), Json::string(model)),
        ("input".to_string(), Json::Array(input_items)),
        ("max_output_tokens".to_string(), Json::from(max_tokens)),
        ("stream".to_string(), Json::from(stream)),
        ("store".to_string(), Json::from(choice.store)),
    ];
    if !instructions.is_empty() {
        entries.push(("instructions".to_string(), Json::string(instructions)));
    }
    if let Some(previous) = &previous_response_id {
        entries.push(("previous_response_id".to_string(), Json::string(previous)));
    }
    let mapped_tools = tools(body);
    append_tools_controls(&mut entries, &mapped_tools, parallel, effort);
    if let Some(choice) = tool_choice(body) {
        entries.push(("tool_choice".to_string(), choice));
    }
    Ok(Prepared {
        body: Json::Object(entries),
        messages,
        store: choice.store,
        previous_response_id,
    })
}

fn append_tools_controls(
    entries: &mut Vec<(String, Json)>,
    tools: &Option<Json>,
    parallel: Option<ParallelToolCalls>,
    effort: Option<&str>,
) {
    if let Some(tools) = tools {
        if let Some(mode) = parallel {
            match mode {
                ParallelToolCalls::Supported => {
                    entries.push(("parallel_tool_calls".to_string(), Json::from(true)))
                }
                ParallelToolCalls::Serialized => {
                    entries.push(("parallel_tool_calls".to_string(), Json::from(false)))
                }
                ParallelToolCalls::Unknown => {}
            }
        }
        entries.push(("tools".to_string(), tools.clone()));
    }
    if let Some(effort) = effort
        && effort != "none"
    {
        entries.push((
            "reasoning".to_string(),
            Json::object(vec![("effort", Json::string(effort))]),
        ));
    }
}

fn input_for(
    messages: &[Json],
    choice: &ChainChoice,
) -> Result<(Option<String>, Vec<Json>), String> {
    if let (Some(previous), Some(prefix_len)) = (&choice.previous_response_id, choice.prefix_len) {
        let new_items = items(messages, Some(prefix_len), true)?;
        if !new_items.is_empty() {
            return Ok((Some(previous.clone()), new_items));
        }
    }
    Ok((None, items(messages, None, false)?))
}

fn items(messages: &[Json], skip: Option<usize>, chained: bool) -> Result<Vec<Json>, String> {
    let mut out = Vec::new();
    for message in messages.iter().skip(skip.unwrap_or(0)) {
        match message.get("role").and_then(Json::as_str) {
            Some("system") | Some("developer") => {}
            Some("assistant") if chained => {}
            Some("assistant") => assistant_items(message, &mut out),
            Some("tool") => out.push(function_call_output(message)?),
            Some("user") | None | Some(_) => {
                let content = multimodal::responses_content_items(message)?;
                if !content.is_empty() {
                    out.push(Json::object(vec![
                        ("role", Json::string("user")),
                        ("content", Json::Array(content)),
                    ]));
                }
            }
        }
    }
    Ok(out)
}

fn assistant_items(message: &Json, out: &mut Vec<Json>) {
    let text = message_text(message);
    if !text.is_empty() {
        out.push(Json::object(vec![
            ("role", Json::string("assistant")),
            (
                "content",
                Json::Array(vec![Json::object(vec![
                    ("type", Json::string("output_text")),
                    ("text", Json::string(text)),
                ])]),
            ),
        ]));
    }
    if let Some(calls) = message.get("tool_calls").and_then(Json::as_array) {
        for call in calls {
            let id = call
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or("call")
                .to_string();
            let function = call.get("function").unwrap_or(&Json::Null);
            let name = function
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            let arguments = match function.get("arguments") {
                Some(Json::String(text)) => text.clone(),
                Some(value) => value.to_string(),
                None => "{}".to_string(),
            };
            out.push(Json::object(vec![
                ("type", Json::string("function_call")),
                ("call_id", Json::string(id)),
                ("name", Json::string(name)),
                ("arguments", Json::string(arguments)),
            ]));
        }
    }
}

fn function_call_output(message: &Json) -> Result<Json, String> {
    let call_id = message
        .get("tool_call_id")
        .and_then(Json::as_str)
        .unwrap_or("call")
        .to_string();
    let has_images = message
        .get("content")
        .and_then(Json::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                matches!(
                    item.get("type").and_then(Json::as_str),
                    Some("image_url" | "input_image" | "image")
                )
            })
        });
    let output = if has_images {
        Json::Array(multimodal::responses_content_items(message)?)
    } else {
        Json::string(message_text(message))
    };
    Ok(Json::object(vec![
        ("type", Json::string("function_call_output")),
        ("call_id", Json::string(call_id)),
        ("output", output),
    ]))
}

fn instructions(messages: &[Json]) -> String {
    messages
        .iter()
        .filter(|message| {
            matches!(
                message.get("role").and_then(Json::as_str),
                Some("system") | Some("developer")
            )
        })
        .map(message_text)
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn message_text(message: &Json) -> String {
    match message.get("content") {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|item| item.get("text").and_then(Json::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(value) if !matches!(value, Json::Null) => value.to_string(),
        _ => String::new(),
    }
}

fn tools(body: &Json) -> Option<Json> {
    let items = body.get("tools").and_then(Json::as_array)?;
    if items.is_empty() {
        return None;
    }
    let mapped: Vec<Json> = items
        .iter()
        .filter_map(|tool| {
            let function = tool.get("function")?;
            let name = function.get("name").and_then(Json::as_str)?;
            let mut entries = vec![
                ("type".to_string(), Json::string("function")),
                ("name".to_string(), Json::string(name)),
            ];
            if let Some(description) = function.get("description").and_then(Json::as_str) {
                entries.push(("description".to_string(), Json::string(description)));
            }
            let parameters = function
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| Json::object(vec![]));
            entries.push(("parameters".to_string(), parameters));
            if let Some(strict) = function.get("strict").and_then(Json::as_bool) {
                entries.push(("strict".to_string(), Json::from(strict)));
            }
            Some(Json::Object(entries))
        })
        .collect();
    Some(Json::Array(mapped))
}

fn tool_choice(body: &Json) -> Option<Json> {
    match body.get("tool_choice")? {
        Json::String(value) if matches!(value.as_str(), "auto" | "none" | "required") => {
            Some(Json::string(value))
        }
        Json::Object(_) => {
            let choice = body.get("tool_choice")?;
            let function = choice.get("function")?;
            let name = function.get("name").and_then(Json::as_str)?;
            Some(Json::object(vec![
                ("type", Json::string("function")),
                ("name", Json::string(name)),
            ]))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
