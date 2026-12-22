//! DeepSeek 1214 hardening: per-turn-class reasoning effort, reasoning-aware
//! output budgets, earlier compaction for the DeepSeek family, the 4-bit
//! quantization exclusion for DeepSeek routes, and silent-completion helpers.
//!
//! The behavior in this module is scoped to DeepSeek routes where it changes
//! provider requests (effort, output headroom, compaction threshold,
//! quantizations). Silent-completion detection and tool-result completion use
//! conservative shapes and are also safe on other chat routes; see
//! `daemon/DEEPSEEK-1214-STATE-BACK.md` for the evidence.

pub mod silent;
pub mod tools;

pub use silent::{
    CompletionContext, SilentFailureKind, detect_silent, silent_attempt_error,
    silent_error_message, silent_kind_from_message,
};
pub use tools::{
    ToolCallInfo, complete_tool_results, parse_anthropic_reasoning, parse_anthropic_tools,
    parse_finish_reason, parse_reasoning, parse_tool_calls, validate_tool_calls,
};

use crate::json::Json;
use crate::provider::routing::RunRequest;
use crate::provider::types::Difficulty;

pub const TOP_EFFORT: &str = "high";
pub const STANDARD_EFFORT: &str = "medium";
pub const ROUTINE_EFFORT: &str = "low";
/// Compaction for the DeepSeek family starts at a few hundred thousand
/// estimated tokens instead of waiting near the 1M-token context limit.
pub const DEEPSEEK_COMPACTION_TRIGGER_TOKENS: u64 = 300_000;
/// One bounded retry per model after a silent HTTP 200 failure, then failover.
pub const MAX_SILENT_RETRIES: u32 = 1;
/// OpenRouter quantization allowlist: every non-4-bit label plus `unknown`,
/// so an unlabelled first-party endpoint is never excluded along with fp4/int4.
pub const ALLOWED_QUANTIZATIONS: &[&str] =
    &["fp32", "fp16", "bf16", "fp8", "int8", "fp6", "unknown"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnClass {
    Routine,
    Standard,
    Judged,
}

pub fn is_deepseek_model(model: &str) -> bool {
    model.to_ascii_lowercase().contains("deepseek")
}

pub fn is_deepseek_route(provider_id: &str, model: &str) -> bool {
    provider_id.eq_ignore_ascii_case("deepseek") || is_deepseek_model(model)
}

pub fn turn_class(request: &RunRequest) -> TurnClass {
    if !request.user_visible || request.difficulty == Difficulty::Trivial {
        TurnClass::Routine
    } else if request.difficulty == Difficulty::Hard || request.needs.tools {
        TurnClass::Judged
    } else {
        TurnClass::Standard
    }
}

pub fn effort_for_class(class: TurnClass) -> &'static str {
    match class {
        TurnClass::Routine => ROUTINE_EFFORT,
        TurnClass::Standard => STANDARD_EFFORT,
        TurnClass::Judged => TOP_EFFORT,
    }
}

/// Effort to send on a direct router request. Non-DeepSeek OpenRouter requests
/// keep the explicit caller choice they had before this hardening.
pub fn direct_effort(
    provider_id: &str,
    provider_kind: crate::provider::types::ProviderKind,
    model: &str,
    request: &RunRequest,
) -> Option<String> {
    if is_deepseek_route(provider_id, model) {
        return Some(effort_for_class(turn_class(request)).to_string());
    }
    if provider_kind == crate::provider::types::ProviderKind::OpenRouter {
        return request.reasoning_effort.clone();
    }
    None
}

pub fn direct_effort_value(provider_id: &str, model: &str, request: &RunRequest) -> Option<String> {
    is_deepseek_route(provider_id, model).then(|| effort_for_class(turn_class(request)).to_string())
}

fn has_tools(body: &Json) -> bool {
    body.get("tools")
        .and_then(Json::as_array)
        .is_some_and(|items| !items.is_empty())
}

fn last_role(body: &Json) -> Option<&str> {
    body.get("messages")
        .and_then(Json::as_array)
        .and_then(|items| items.last())
        .and_then(|message| message.get("role"))
        .and_then(Json::as_str)
}

/// Proxy turn class: a tool-result continuation is routine; an initial turn
/// with tools (coding/agent work) is judged.
pub fn proxy_turn_class(body: &Json) -> TurnClass {
    if last_role(body) == Some("tool") || !has_tools(body) {
        TurnClass::Routine
    } else {
        TurnClass::Judged
    }
}

pub fn proxy_effort(provider_id: &str, model: &str, body: &Json) -> Option<&'static str> {
    is_deepseek_route(provider_id, model).then(|| effort_for_class(proxy_turn_class(body)))
}

/// Adds room for reasoning tokens inside the same completion budget, then
/// clamps to the model's declared output maximum.
pub fn output_ceiling(base: u32, model_max: u32, effort: &str) -> u32 {
    let headroom = match effort {
        TOP_EFFORT => 2_048,
        STANDARD_EFFORT => 1_024,
        _ => 512,
    };
    base.saturating_add(headroom).min(model_max.max(1)).max(1)
}

/// Effective layer-two compaction threshold. DeepSeek routes cap the
/// configured fraction at DEEPSEEK_COMPACTION_TRIGGER_TOKENS so long runs
/// compact around 300k estimated tokens rather than near a 1M limit.
pub fn compaction_threshold(model: &str, context_length: u32, fraction: f64) -> u64 {
    let estimated = (f64::from(context_length) * fraction).floor();
    let base = if estimated.is_finite() && estimated > 0.0 {
        estimated as u64
    } else {
        1
    };
    if is_deepseek_model(model) {
        base.min(DEEPSEEK_COMPACTION_TRIGGER_TOKENS)
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::ProviderKind;

    #[test]
    fn effort_is_per_turn_class_and_judged_is_top() {
        let mut request = RunRequest::new("routine");
        assert_eq!(
            direct_effort_value("openrouter", "vendor/cheap", &request),
            None
        );
        assert_eq!(
            direct_effort_value("openrouter", "deepseek/deepseek-v4.1-flash", &request),
            Some("medium".to_string())
        );
        request.difficulty = Difficulty::Trivial;
        assert_eq!(
            direct_effort_value("openrouter", "deepseek/deepseek-v4.1-flash", &request),
            Some("low".to_string())
        );
        request.difficulty = Difficulty::Standard;
        assert_eq!(turn_class(&request), TurnClass::Standard);
        request.needs.tools = true;
        assert_eq!(turn_class(&request), TurnClass::Judged);
        assert_eq!(
            direct_effort_value("openrouter", "deepseek/deepseek-v4.1-flash", &request),
            Some("high".to_string())
        );
        request.user_visible = false;
        assert_eq!(turn_class(&request), TurnClass::Routine);
        assert_eq!(
            direct_effort(
                "openrouter",
                ProviderKind::OpenRouter,
                "vendor/cheap",
                &request
            ),
            None
        );
    }

    #[test]
    fn output_ceiling_reserves_reasoning_room_within_model_max() {
        assert_eq!(super::output_ceiling(256, 8_192, "low"), 768);
        assert_eq!(super::output_ceiling(256, 8_192, "high"), 2_304);
        assert_eq!(super::output_ceiling(1_000, 1_000, "high"), 1_000);
    }

    #[test]
    fn deepseek_compaction_caps_at_a_few_hundred_thousand_tokens() {
        assert_eq!(
            compaction_threshold("deepseek/deepseek-v4.1-flash", 1_048_576, 0.70),
            DEEPSEEK_COMPACTION_TRIGGER_TOKENS
        );
        assert_eq!(
            compaction_threshold("vendor/cheap", 1_048_576, 0.70),
            734_003
        );
        assert_eq!(compaction_threshold("deepseek/x", 200, 0.70), 140);
    }
}
