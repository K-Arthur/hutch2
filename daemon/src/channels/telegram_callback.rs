//! Callback-query handling for Telegram inline approval buttons.
//!
//! Every callback is checked against the paired user, the authorized private
//! chat, the exact prompt message that was sent and the actions that prompt
//! offered. Decisions go through the existing policy decision path with
//! `decided_by: "telegram"`; stale, duplicate or forged taps never execute.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::policy::ApprovalState;

use super::approval_prompt;
use super::config::TelegramSettings;
use super::identity;
use super::prompts::{self, PromptRecord};
use super::telegram_api::TelegramApi;

struct Callback {
    id: String,
    sender: String,
    chat_id: String,
    chat_type: String,
    message_id: String,
    data: String,
}

struct Target {
    token: String,
    action: String,
}

pub fn handle(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    settings: &TelegramSettings,
    query: &Json,
) -> Result<(), String> {
    let Some(callback) = parse_callback(query) else {
        record_refusal(state, None, "malformed callback query", None);
        return Ok(());
    };
    if !authorized(&callback, settings) {
        record_refusal(
            state,
            None,
            "callback from unpaired user or unauthorized chat",
            Some(&callback),
        );
        let _ = api.answer_callback_query(&callback.id, "Not allowed.", false);
        return Ok(());
    }
    let Some(target) = parse_data(&callback.data) else {
        record_refusal(state, None, "malformed callback data", Some(&callback));
        let _ = api.answer_callback_query(&callback.id, "Unknown action.", false);
        return Ok(());
    };
    let records = state.store.records().map_err(|error| error.to_string())?;
    let Some(prompt) = prompts::find_by_token(&records, &target.token) else {
        record_refusal(state, None, "callback token not found", Some(&callback));
        let _ =
            api.answer_callback_query(&callback.id, "This request is no longer available.", false);
        return Ok(());
    };
    if !matches_prompt(&callback, &prompt, &target.action) {
        record_refusal(
            state,
            Some(&prompt.run_id),
            "callback does not match the prompt that was offered",
            Some(&callback),
        );
        let _ =
            api.answer_callback_query(&callback.id, "This request is no longer available.", false);
        return Ok(());
    }
    process(state, api, &callback, &prompt, &target)
}

fn process(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    callback: &Callback,
    prompt: &PromptRecord,
    target: &Target,
) -> Result<(), String> {
    let current = state
        .agent_gate
        .approval(&prompt.approval_id)
        .map_err(|error| error.to_string())?;
    let Some(approval) = current else {
        let _ =
            api.answer_callback_query(&callback.id, "This request is no longer available.", false);
        record_refusal(
            state,
            Some(&prompt.run_id),
            "approval missing for callback",
            Some(callback),
        );
        return Ok(());
    };
    if approval.state != ApprovalState::Pending {
        return settled(state, api, callback, prompt, &approval, true);
    }
    decide_callback(state, api, callback, prompt, &approval, target)
}

fn decide_callback(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    callback: &Callback,
    prompt: &PromptRecord,
    approval: &crate::policy::Approval,
    target: &Target,
) -> Result<(), String> {
    let decision = if target.action == "approve" {
        "approve_once"
    } else {
        "deny"
    };
    match state
        .agent_gate
        .decide_with_rule(&approval.id, decision, "telegram", None)
    {
        Ok(decided) => {
            let message = if decision == "deny" {
                "Denied. Nothing ran."
            } else {
                "Approved once. Hutch is continuing."
            };
            let _ = api.answer_callback_query(&callback.id, message, false);
            update_prompt(state, api, prompt, &decided);
            Ok(())
        }
        Err(error) => decision_refused(state, api, callback, prompt, approval, &error.message),
    }
}

fn decision_refused(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    callback: &Callback,
    prompt: &PromptRecord,
    approval: &crate::policy::Approval,
    message: &str,
) -> Result<(), String> {
    record_refusal(
        state,
        Some(&prompt.run_id),
        &format!("telegram decision refused: {message}"),
        Some(callback),
    );
    let current = state
        .agent_gate
        .approval(&approval.id)
        .map_err(|error| error.to_string())?;
    match current {
        Some(approval) if approval.state != ApprovalState::Pending => {
            settled(state, api, callback, prompt, &approval, false)
        }
        _ => {
            let _ = api.answer_callback_query(
                &callback.id,
                "That decision could not be recorded. Nothing ran.",
                true,
            );
            Ok(())
        }
    }
}

fn settled(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    callback: &Callback,
    prompt: &PromptRecord,
    approval: &crate::policy::Approval,
    duplicate: bool,
) -> Result<(), String> {
    let word = match approval.state {
        ApprovalState::Approved => "Already approved.",
        ApprovalState::Denied => "Already denied.",
        ApprovalState::Expired => "Expired. Nothing ran.",
        ApprovalState::Withdrawn => "Withdrawn. Nothing ran.",
        ApprovalState::Pending => "Still waiting.",
    };
    let _ = api.answer_callback_query(&callback.id, word, false);
    if duplicate {
        record_refusal(
            state,
            Some(&prompt.run_id),
            "duplicate or stale approval callback",
            Some(callback),
        );
    }
    update_prompt(state, api, prompt, approval);
    Ok(())
}

fn update_prompt(
    state: &Arc<ChannelState>,
    api: &TelegramApi,
    prompt: &PromptRecord,
    approval: &crate::policy::Approval,
) {
    let text = approval_prompt::render_settled(approval);
    if let Err(error) = api.edit_message_text(&prompt.chat_id, &prompt.message_id, &text) {
        eprintln!(
            "hutch telegram approvals: cannot update prompt {}: {}",
            prompt.approval_id,
            api.redact(&error.message)
        );
        return;
    }
    if let Err(error) =
        prompts::record_prompt_updated(&state.store, prompt, approval.state.as_str())
    {
        eprintln!("hutch telegram approvals: {error}");
    }
}

fn parse_callback(query: &Json) -> Option<Callback> {
    let id = query.get("id").and_then(Json::as_str)?.to_string();
    let sender = query
        .get("from")
        .and_then(|from| from.get("id"))
        .and_then(json_id)?;
    let message = query.get("message")?;
    let chat = message.get("chat")?;
    let chat_id = chat.get("id").and_then(json_id)?;
    let chat_type = chat
        .get("type")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let message_id = message.get("message_id").and_then(json_id)?;
    let data = query.get("data").and_then(Json::as_str)?.to_string();
    Some(Callback {
        id,
        sender,
        chat_id,
        chat_type,
        message_id,
        data,
    })
}

fn authorized(callback: &Callback, settings: &TelegramSettings) -> bool {
    if !identity::telegram_paired(&settings.paired_user_id, &callback.sender) {
        return false;
    }
    if callback.chat_type != "private" {
        return false;
    }
    settings
        .chat_id
        .as_deref()
        .is_some_and(|chat_id| !chat_id.is_empty() && chat_id == callback.chat_id)
}

fn parse_data(data: &str) -> Option<Target> {
    let mut parts = data.split(':');
    if parts.next() != Some("approval") {
        return None;
    }
    let token = parts.next()?;
    let action = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if token.len() != 32 || !token.chars().all(|character| character.is_ascii_hexdigit()) {
        return None;
    }
    if !matches!(action, "approve" | "deny") {
        return None;
    }
    Some(Target {
        token: token.to_string(),
        action: action.to_string(),
    })
}

fn matches_prompt(callback: &Callback, prompt: &PromptRecord, action: &str) -> bool {
    prompt.chat_id == callback.chat_id
        && prompt.message_id == callback.message_id
        && prompt
            .offered_actions
            .iter()
            .any(|offered| offered == action)
}

fn record_refusal(
    state: &Arc<ChannelState>,
    run_id: Option<&str>,
    detail: &str,
    callback: Option<&Callback>,
) {
    let raw = Json::object(vec![
        ("channel", Json::string("telegram")),
        ("detail", Json::string(detail)),
        (
            "sender",
            Json::from(callback.map(|item| item.sender.clone())),
        ),
        (
            "chat_id",
            Json::from(callback.map(|item| item.chat_id.clone())),
        ),
        (
            "message_id",
            Json::from(callback.map(|item| item.message_id.clone())),
        ),
    ]);
    if let Err(error) = prompts::record_callback_refused(&state.store, run_id, raw) {
        eprintln!("hutch telegram approvals: cannot record refusal: {error}");
    }
}

fn json_id(value: &Json) -> Option<String> {
    match value {
        Json::String(text) if !text.is_empty() => Some(text.clone()),
        Json::Int(number) => Some(number.to_string()),
        _ => None,
    }
}
