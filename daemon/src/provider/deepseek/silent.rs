use crate::json::Json;
use crate::provider::request::{AttemptError, FallbackTrigger, ProviderAnswer};

use super::tools::validate_tool_calls;

pub const SILENT_ERROR_PREFIX: &str = "silent_completion:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SilentFailureKind {
    ProseToolCalls,
    EmptyAfterToolResult,
    UnfinishedStop,
    InvalidToolArguments,
}

impl SilentFailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProseToolCalls => "prose_tool_calls",
            Self::EmptyAfterToolResult => "empty_after_tool_result",
            Self::UnfinishedStop => "unfinished_stop",
            Self::InvalidToolArguments => "invalid_tool_arguments",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::ProseToolCalls => {
                "the model wrote tool calls in prose instead of returning tool_calls"
            }
            Self::EmptyAfterToolResult => {
                "the model returned empty content, empty reasoning and zero completion tokens after a tool result; escalate to a fresh session"
            }
            Self::UnfinishedStop => {
                "the model stopped after one unfinished sentence without calling a tool"
            }
            Self::InvalidToolArguments => {
                "the model returned tool call arguments that are not valid JSON"
            }
        }
    }

    pub fn fresh_session_needed(self) -> bool {
        matches!(self, Self::EmptyAfterToolResult)
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "prose_tool_calls" => Some(Self::ProseToolCalls),
            "empty_after_tool_result" => Some(Self::EmptyAfterToolResult),
            "unfinished_stop" => Some(Self::UnfinishedStop),
            "invalid_tool_arguments" => Some(Self::InvalidToolArguments),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CompletionContext {
    pub has_tools: bool,
    pub after_tool_result: bool,
}

impl CompletionContext {
    pub fn from_body(body: &Json) -> Self {
        let has_tools = body
            .get("tools")
            .and_then(Json::as_array)
            .is_some_and(|items| !items.is_empty());
        let after_tool_result = body
            .get("messages")
            .and_then(Json::as_array)
            .and_then(|items| items.last())
            .and_then(|message| message.get("role"))
            .and_then(Json::as_str)
            == Some("tool");
        Self {
            has_tools,
            after_tool_result,
        }
    }
}

pub fn silent_error_message(kind: SilentFailureKind) -> String {
    format!("{SILENT_ERROR_PREFIX}{}:{}", kind.as_str(), kind.detail())
}

pub fn silent_kind_from_message(message: &str) -> Option<SilentFailureKind> {
    let rest = message.strip_prefix(SILENT_ERROR_PREFIX)?;
    let kind = rest.split(':').next().unwrap_or("");
    SilentFailureKind::parse(kind)
}

pub fn silent_attempt_error(kind: SilentFailureKind) -> AttemptError {
    AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message: silent_error_message(kind),
        retry_after_seconds: None,
    }
}

pub fn detect_silent(
    answer: &ProviderAnswer,
    context: &CompletionContext,
) -> Option<SilentFailureKind> {
    if !answer.tool_calls.is_empty() {
        return (!validate_tool_calls(&answer.tool_calls))
            .then_some(SilentFailureKind::InvalidToolArguments);
    }
    if context.has_tools && prose_tool_call(&answer.content) {
        return Some(SilentFailureKind::ProseToolCalls);
    }
    if context.after_tool_result
        && answer.content.trim().is_empty()
        && answer.reasoning.trim().is_empty()
        && answer.output_tokens == 0
    {
        return Some(SilentFailureKind::EmptyAfterToolResult);
    }
    if context.has_tools
        && is_stop(answer.finish_reason.as_deref())
        && unfinished_stop(&answer.content)
    {
        return Some(SilentFailureKind::UnfinishedStop);
    }
    None
}

fn is_stop(finish_reason: Option<&str>) -> bool {
    matches!(
        finish_reason,
        None | Some("stop" | "end_turn" | "stop_sequence" | "completed")
    )
}

fn prose_tool_call(content: &str) -> bool {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    for marker in [
        "<tool_call",
        "<tool",
        "<|tool",
        "<｜tool",
        "｜tool",
        "tool▁call",
        "[tool_calls]",
        "\"tool_calls\"",
        "\"function_call\"",
        "<function_calls",
        "<invoke",
    ] {
        if lower.contains(marker) {
            return true;
        }
    }
    lower.contains("\"name\"")
        && (lower.contains("\"arguments\"") || lower.contains("\"parameters\""))
}

fn unfinished_stop(content: &str) -> bool {
    let trimmed = content.trim();
    if trimmed.is_empty() || trimmed.len() > 240 || trimmed.lines().count() > 2 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(':') || lower.ends_with("...") {
        return true;
    }
    [
        "i'll ",
        "i will ",
        "let me ",
        "let's ",
        "next,",
        "next i ",
        "now i ",
        "i'm going to ",
        "i am going to ",
        "i need to ",
        "first,",
        "checking ",
        "running the ",
        "about to ",
        "proceeding to ",
    ]
    .iter()
    .any(|marker| lower.starts_with(marker) || lower.contains(marker))
}
