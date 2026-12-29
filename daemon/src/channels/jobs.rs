use std::sync::Arc;

use crate::bots::config::MAIN_BOT_ID;
use crate::channel::ChannelState;
use crate::conversations::{CreateRequest, PostOutcome, PostRequest, TurnExtras};
use crate::json::Json;
use crate::store::Store;

use super::identity;
use super::records::{self, ChannelTarget};

pub struct Incoming {
    pub channel: String,
    pub sender: String,
    pub conversation_key: String,
    pub message_id: String,
    pub message: String,
    pub target: ChannelTarget,
}

pub fn handle_incoming(state: &Arc<ChannelState>, incoming: Incoming) -> Vec<String> {
    match process(state, &incoming) {
        Ok(replies) => replies,
        Err(error) => {
            eprintln!("hutch channel {}: {error}", incoming.channel);
            let _ = record_failed(state, &incoming, &error);
            vec!["Hutch could not handle this message right now.".to_string()]
        }
    }
}

fn process(state: &Arc<ChannelState>, incoming: &Incoming) -> Result<Vec<String>, String> {
    let store = store_of(state)?;
    let records = records::read_records(&store)?;
    let job = records::find_job(&records, &incoming.conversation_key);
    let pending = job
        .as_ref()
        .map(|item| records::pending_approvals(&records, &item.job_chat_id))
        .unwrap_or_default();
    if !pending.is_empty() && identity::is_approval_reply(&incoming.message) {
        return refuse_approval(
            &store,
            incoming,
            job.as_ref().map(|j| j.job_chat_id.as_str()),
            &pending,
        );
    }
    if !pending.is_empty() {
        return refuse_waiting(
            &store,
            incoming,
            job.as_ref().map(|j| j.job_chat_id.as_str()),
            &pending,
        );
    }
    start_or_steer(state, &store, &records, incoming, job)
}

fn refuse_approval(
    store: &Store,
    incoming: &Incoming,
    job_chat_id: Option<&str>,
    pending: &[records::PendingApproval],
) -> Result<Vec<String>, String> {
    let run_id = pending
        .first()
        .map(|item| item.run_id.clone())
        .ok_or_else(|| "pending approval has no run".to_string())?;
    let approval_ids: Vec<Json> = pending
        .iter()
        .map(|item| Json::string(&item.approval_id))
        .collect();
    let raw = refusal_record(incoming, job_chat_id, identity::REFUSAL_APPROVAL);
    let raw = with_approvals(raw, approval_ids);
    records::record_refusal(
        store,
        Some(&run_id),
        &incoming.channel,
        "channel approval reply refused",
        raw,
    )?;
    Ok(vec![identity::REFUSAL_APPROVAL.to_string()])
}

/// A message that arrives while its job waits for an approval is refused, so
/// a channel reply can never be taken as the decision.
fn refuse_waiting(
    store: &Store,
    incoming: &Incoming,
    job_chat_id: Option<&str>,
    pending: &[records::PendingApproval],
) -> Result<Vec<String>, String> {
    let raw = refusal_record(incoming, job_chat_id, identity::REFUSAL_WAITING);
    records::record_refusal(
        store,
        Some(&pending[0].run_id),
        &incoming.channel,
        "channel message while approval pending",
        raw,
    )?;
    Ok(vec![identity::REFUSAL_WAITING.to_string()])
}

/// Posts the message into the peer's channel conversation. The turn starts
/// at once when the main agent is free, and otherwise waits for it instead
/// of being refused; the reply goes back to the channel when its run ends.
fn start_or_steer(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &[Json],
    incoming: &Incoming,
    job: Option<records::ChannelJob>,
) -> Result<Vec<String>, String> {
    let existing = job.is_some();
    let title = match &job {
        Some(item) => item.title.clone(),
        None => records::trim_title(&incoming.message, 64),
    };
    let peer = format!("{}:{}", incoming.channel, incoming.sender);
    let conversation = state
        .conversations
        .keyed(CreateRequest {
            kind: "channel".to_string(),
            agent_id: MAIN_BOT_ID.to_string(),
            title: Some(title.clone()),
            key: Some(format!("chan:{}", incoming.conversation_key)),
            peer: Some(peer.clone()),
            members: Vec::new(),
            mention_rule: None,
        })
        .map_err(|error| error.message)?;
    let job_id = match &job {
        Some(item) => item.job_chat_id.clone(),
        None => format!("job-{conversation}"),
    };
    let first_turn = state
        .conversations
        .get(&conversation)
        .map(|meta| meta.message_count == 0)
        .unwrap_or(true);
    let action = if existing { "steer" } else { "start" };
    let request = PostRequest {
        author_kind: "peer",
        author_id: Some(peer),
        text: incoming.message.clone(),
        prompt: (existing && first_turn)
            .then(|| build_prompt(records, &job_id, true, &incoming.message)),
        in_reply_to: None,
        deadline: None,
        extras: TurnExtras {
            origin_channel: Some(incoming.channel.clone()),
            channel_record: Some(channel_message_record(incoming, &job_id, &title, action)),
            ..TurnExtras::default()
        },
    };
    match state.conversations.post_now(&conversation, request) {
        Ok(PostOutcome::Started { .. }) => Ok(vec![acknowledgement(existing, &title)]),
        Ok(PostOutcome::Queued { .. }) => Ok(vec![format!(
            "Hutch queued this for the job chat: {title}. It starts when the current task finishes."
        )]),
        Ok(PostOutcome::Ended { detail, .. }) => {
            failed(store, incoming, 409, "turn_refused", &detail)
        }
        Err(error) => failed(store, incoming, error.status, error.code, &error.message),
    }
}

fn failed(
    store: &Store,
    incoming: &Incoming,
    status: u16,
    code: &str,
    message: &str,
) -> Result<Vec<String>, String> {
    let raw = failure_record(incoming, status, code, message);
    records::record_refusal(
        store,
        None,
        &incoming.channel,
        "channel message failed",
        raw,
    )?;
    Ok(vec![format!(
        "Hutch could not start the job chat: {message}"
    )])
}

fn record_failed(
    state: &Arc<ChannelState>,
    incoming: &Incoming,
    error: &str,
) -> Result<(), String> {
    let store = store_of(state)?;
    let raw = Json::object(vec![
        ("channel", Json::string(&incoming.channel)),
        ("sender", Json::string(&incoming.sender)),
        ("message_id", Json::string(&incoming.message_id)),
        ("detail", Json::string(error)),
    ]);
    records::record_refusal(
        &store,
        None,
        &incoming.channel,
        "channel message failed",
        raw,
    )
}

pub fn store_of(state: &Arc<ChannelState>) -> Result<Arc<Store>, String> {
    state
        .supervisor
        .lock()
        .map(|supervisor| supervisor.store())
        .map_err(|error| format!("the supervisor is unavailable: {error}"))
}

fn build_prompt(records: &[Json], job_id: &str, existing: bool, message: &str) -> String {
    if !existing {
        return message.to_string();
    }
    let turns = records::prior_turns(records, job_id);
    let start = turns.len().saturating_sub(4);
    let mut lines = vec!["[Job chat context - earlier turns in this job chat]".to_string()];
    for (user, assistant) in &turns[start..] {
        lines.push(format!("User: {user}"));
        if let Some(assistant) = assistant
            && !assistant.trim().is_empty()
        {
            lines.push(format!("Assistant: {}", assistant.trim()));
        }
    }
    lines.push("[New channel message]".to_string());
    lines.push(message.to_string());
    lines.join("\n")
}

fn acknowledgement(existing: bool, title: &str) -> String {
    if existing {
        format!("Hutch added this to the job chat: {title}.")
    } else {
        format!(
            "Hutch opened a job chat: {title}. Follow it in Hutch; decisions happen on the desktop or phone approval surface."
        )
    }
}

fn channel_message_record(incoming: &Incoming, job_id: &str, title: &str, action: &str) -> Json {
    Json::object(vec![
        ("channel", Json::string(&incoming.channel)),
        ("conversation_key", Json::string(&incoming.conversation_key)),
        ("job_chat_id", Json::string(job_id)),
        ("title", Json::string(title)),
        ("message", Json::string(&incoming.message)),
        ("message_id", Json::string(&incoming.message_id)),
        ("sender", Json::string(&incoming.sender)),
        ("action", Json::string(action)),
        ("target", incoming.target.to_json()),
    ])
}

fn refusal_record(incoming: &Incoming, job_id: Option<&str>, reply: &str) -> Json {
    Json::object(vec![
        ("channel", Json::string(&incoming.channel)),
        ("sender", Json::string(&incoming.sender)),
        ("message_id", Json::string(&incoming.message_id)),
        ("conversation_key", Json::string(&incoming.conversation_key)),
        ("job_chat_id", Json::from(job_id.map(str::to_string))),
        ("message", Json::string(&incoming.message)),
        ("reply", Json::string(reply)),
    ])
}

fn failure_record(incoming: &Incoming, status: u16, code: &str, message: &str) -> Json {
    Json::object(vec![
        ("channel", Json::string(&incoming.channel)),
        ("sender", Json::string(&incoming.sender)),
        ("message_id", Json::string(&incoming.message_id)),
        ("status", Json::from(u32::from(status))),
        ("code", Json::string(code)),
        ("detail", Json::string(message)),
    ])
}

fn with_approvals(mut raw: Json, approval_ids: Vec<Json>) -> Json {
    if let Json::Object(entries) = &mut raw {
        entries.push(("approval_ids".to_string(), Json::Array(approval_ids)));
    }
    raw
}

/// Send pending notices and ended-run replies. Telegram passes
/// `approval_notices = false` while inline prompts are active so one parked
/// action never produces two messages.
pub fn poll_notifications_with(
    state: &Arc<ChannelState>,
    channel: &str,
    approval_notices: bool,
    send: &mut dyn FnMut(&ChannelTarget, &str) -> Result<(), String>,
) -> Result<(), String> {
    let store = store_of(state)?;
    let mut records = records::read_records(&store)?;
    let mut job_ids: Vec<String> = Vec::new();
    for item in records::channel_messages(&records) {
        if item.channel == channel && !job_ids.contains(&item.job_chat_id) {
            job_ids.push(item.job_chat_id);
        }
    }
    for job_id in job_ids {
        let Some(target) = records::job_target(&records, &job_id) else {
            continue;
        };
        let pending = records::pending_approvals(&records, &job_id);
        if approval_notices {
            send_notices(&store, &mut records, channel, &pending, &target, send)?;
        }
        send_replies(&store, &mut records, channel, &job_id, &target, send)?;
    }
    Ok(())
}

fn send_notices(
    store: &Store,
    records: &mut Vec<Json>,
    channel: &str,
    pending: &[records::PendingApproval],
    target: &ChannelTarget,
    send: &mut dyn FnMut(&ChannelTarget, &str) -> Result<(), String>,
) -> Result<(), String> {
    for approval in pending {
        if records::has_marker(
            records,
            &approval.run_id,
            "approval notice sent",
            "approval_id",
            &approval.approval_id,
        ) {
            continue;
        }
        let text = format!(
            "Action waiting for approval in Hutch: {}. Decide on the Hutch desktop or phone approval surface; replies in this channel cannot approve.",
            approval.summary
        );
        send(target, &text)?;
        let marker = records::record_marker(
            store,
            &approval.run_id,
            "approval notice sent",
            Json::object(vec![
                ("approval_id", Json::string(&approval.approval_id)),
                ("channel", Json::string(channel)),
                ("text", Json::string(&text)),
            ]),
        )?;
        records.push(marker);
    }
    Ok(())
}

fn send_replies(
    store: &Store,
    records: &mut Vec<Json>,
    channel: &str,
    job_id: &str,
    target: &ChannelTarget,
    send: &mut dyn FnMut(&ChannelTarget, &str) -> Result<(), String>,
) -> Result<(), String> {
    let runs = records::job_runs(records, job_id);
    for item in runs {
        if records::has_marker(
            records,
            &item.run_id,
            "channel reply sent",
            "run_id",
            &item.run_id,
        ) {
            continue;
        }
        let Some(content) = records::run_ended_content(records, &item.run_id) else {
            continue;
        };
        let text = content.trim();
        if text.is_empty() {
            continue;
        }
        send(target, text)?;
        let marker = records::record_marker(
            store,
            &item.run_id,
            "channel reply sent",
            Json::object(vec![
                ("run_id", Json::string(&item.run_id)),
                ("channel", Json::string(channel)),
            ]),
        )?;
        records.push(marker);
    }
    Ok(())
}
