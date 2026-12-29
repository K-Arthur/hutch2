use std::path::Path;

use hutch_policy::{
    Action, ActionClass, Decision, IntentCheck, PolicyDecision, ReasonCode, RuleState, ScopeKind,
    TargetKind, Thread,
};

use crate::json::Json;
use crate::provider::{IntentCheckCall, IntentCheckOutcome, IntentVote};
use crate::store::Store;

use super::evaluate::RunContext;
use super::{Approval, PolicyGate, RuleView};

pub(super) const SOURCE: &str = "hutch:intent";

#[derive(Clone, Debug)]
pub(super) struct ChannelOrigin {
    pub recipients: Vec<String>,
    pub thread_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IntentVoteKind {
    Allow,
    Flag,
    Unavailable,
}

#[derive(Clone, Debug)]
pub(super) struct IntentOutcome {
    pub kind: IntentVoteKind,
    pub configured: bool,
    pub reason: String,
    pub checker_provider: Option<String>,
    pub checker_model: Option<String>,
    pub acting_provider: Option<String>,
    pub acting_model: Option<String>,
}

#[cfg(test)]
#[path = "intent_routine_tests.rs"]
mod routine_intent_tests;

pub(super) fn stated_intent(
    app_data: &Path,
    bot_id: &str,
    prompt: &str,
    origin_ref: Option<&str>,
) -> String {
    if let Some(rest) = origin_ref.and_then(|origin| origin.strip_prefix("routine:")) {
        return routine_intent(app_data, rest, prompt);
    }
    let standing = origin_ref
        .is_some_and(|origin| origin.starts_with("schedule:") || origin.starts_with("trigger:"));
    if !standing {
        return prompt.to_string();
    }
    match crate::bots::config::load_optional(app_data, bot_id) {
        Ok(Some(bot)) if !bot.job_description.trim().is_empty() => bot.job_description,
        _ => prompt.to_string(),
    }
}

/// A routine step's stated intent is the person's instruction for that step,
/// never a webhook/watcher event appended to the prompt as untrusted data.
fn routine_intent(app_data: &Path, rest: &str, prompt: &str) -> String {
    let (id, index) = match rest.split_once(":step:") {
        Some((id, index)) => (id, index.parse::<usize>().ok()),
        None => (rest, Some(0)),
    };
    if let Ok(Some(routine)) = crate::routines::store::load(app_data, id) {
        if let Some(step) = index.and_then(|index| routine.steps.get(index))
            && let crate::routines::model::Step::AgentTurn { instruction } = step
        {
            return instruction.clone();
        }
        if let Some(crate::routines::model::Step::AgentTurn { instruction }) = routine
            .steps
            .iter()
            .find(|step| matches!(step, crate::routines::model::Step::AgentTurn { .. }))
        {
            return instruction.clone();
        }
    }
    prompt
        .split("\n\nTriggered event:\n")
        .next()
        .unwrap_or(prompt)
        .to_string()
}

pub(super) fn channel_origin(records: &[Json], run_id: &str) -> Option<ChannelOrigin> {
    let mut origin = None;
    for record in records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:channel")
            || record.get("reason").and_then(Json::as_str) != Some("channel message")
            || record.get("run_id").and_then(Json::as_str) != Some(run_id)
        {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        let Some(chat_id) = raw
            .get("target")
            .and_then(|target| target.get("chat_id"))
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let thread_id = raw
            .get("job_chat_id")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .or_else(|| raw.get("conversation_key").and_then(Json::as_str))
            .unwrap_or(chat_id)
            .to_string();
        origin = Some(ChannelOrigin {
            recipients: vec![chat_id.to_string()],
            thread_id,
        });
    }
    origin
}

pub(super) fn prepare_send(action: &mut Action, channel: Option<&ChannelOrigin>) {
    if action.class != ActionClass::Send {
        return;
    }
    if action.recipients.is_empty()
        && let Some(channel) = channel
    {
        action.recipients = channel.recipients.clone();
    }
}

pub(super) fn send_thread(
    action: &Action,
    channel: Option<&ChannelOrigin>,
    rules: &[RuleView],
    now: &str,
) -> Option<Thread> {
    if action.class != ActionClass::Send {
        return None;
    }
    // Mail sends always park for a person; never inherit a thread/channel rule.
    if matches!(action.tool.as_str(), "mail.send" | "hutch.mail_send") {
        return None;
    }
    if let Some(channel) = channel {
        return Some(Thread {
            id: channel.thread_id.clone(),
            user_participated: true,
            same_recipients: same_recipients(&action.recipients, &channel.recipients),
            attachment_count: action.attachments.len() as u32,
        });
    }
    for rule in rules {
        let Some(exception) = matching_send_rule(rule, action, now) else {
            continue;
        };
        let same = exception.same_recipients
            && action.recipients.len() == 1
            && action.recipients[0] == rule.scope.value;
        return Some(Thread {
            id: exception.thread_id.clone(),
            user_participated: exception.user_participated,
            same_recipients: same,
            attachment_count: action.attachments.len() as u32,
        });
    }
    None
}

fn matching_send_rule<'a>(
    rule: &'a RuleView,
    action: &Action,
    now: &str,
) -> Option<&'a hutch_policy::SendException> {
    if rule.action_class != ActionClass::Send
        || rule.effective_state(now) != RuleState::Active
        || rule.scope.kind != ScopeKind::Sender
    {
        return None;
    }
    let exception = rule.send_exception.as_ref()?;
    let recipient_hit = action
        .recipients
        .iter()
        .any(|recipient| recipient == &rule.scope.value)
        || (action.target.kind == TargetKind::Recipient && action.target.value == rule.scope.value);
    recipient_hit.then_some(exception)
}

fn same_recipients(left: &[String], right: &[String]) -> bool {
    left.len() == right.len() && left.iter().all(|recipient| right.contains(recipient))
}

pub(super) fn run_checker(
    gate: &PolicyGate,
    run_id: &str,
    context: &RunContext,
    action: &Action,
    content: &str,
) -> IntentOutcome {
    let attachments: Vec<String> = action
        .attachments
        .iter()
        .map(|attachment| attachment.name.clone())
        .collect();
    let call = IntentCheckCall {
        run_id,
        bot_id: &context.bot_id,
        acting_provider: context.provider.as_deref(),
        acting_model: context.model.as_deref(),
        stated_intent: &context.stated_intent,
        action_class: action.class.as_str(),
        action_tool: &action.tool,
        target_kind: action.target.kind.as_str(),
        target_value: &action.target.value,
        content,
        recipients: &action.recipients,
        attachments: &attachments,
        amount_usd: action.amount.and_then(|money| money.amount_usd),
        reversible: action.reversible,
    };
    from_provider(
        gate.checker.check_intent(&call),
        context.provider.clone(),
        context.model.clone(),
    )
}

fn from_provider(
    outcome: IntentCheckOutcome,
    acting_provider: Option<String>,
    acting_model: Option<String>,
) -> IntentOutcome {
    match outcome {
        IntentCheckOutcome::Vote(vote) => IntentOutcome {
            kind: match vote.vote {
                IntentVote::Allow => IntentVoteKind::Allow,
                IntentVote::Flag => IntentVoteKind::Flag,
            },
            configured: true,
            reason: vote.reason,
            checker_provider: Some(vote.provider),
            checker_model: Some(vote.model),
            acting_provider,
            acting_model,
        },
        IntentCheckOutcome::Unavailable {
            configured,
            reason,
            provider,
            model,
        } => IntentOutcome {
            kind: IntentVoteKind::Unavailable,
            configured,
            reason,
            checker_provider: provider,
            checker_model: model,
            acting_provider,
            acting_model,
        },
    }
}

pub(super) fn resolve_decision(
    provisional: PolicyDecision,
    outcome: &IntentOutcome,
    action: &Action,
    mut run: impl FnMut(IntentCheck) -> PolicyDecision,
) -> PolicyDecision {
    match outcome.kind {
        IntentVoteKind::Allow => provisional,
        IntentVoteKind::Flag => {
            let mut decision = run(IntentCheck::Flagged);
            decision.explanation =
                format!("intent checker flagged this action: {}", outcome.reason);
            decision
        }
        IntentVoteKind::Unavailable => unavailable_decision(provisional, outcome, action, &mut run),
    }
}

fn unavailable_decision(
    provisional: PolicyDecision,
    outcome: &IntentOutcome,
    action: &Action,
    run: &mut impl FnMut(IntentCheck) -> PolicyDecision,
) -> PolicyDecision {
    if provisional.decision != Decision::Allow {
        return provisional;
    }
    let send_rule = provisional.reason_code == ReasonCode::AllowedByStandingRule
        && action.class == ActionClass::Send;
    if send_rule {
        let mut decision = run(IntentCheck::NotRun);
        decision.explanation = format!(
            "standing rule covers the thread, but the intent checker is unavailable: {}",
            outcome.reason
        );
        return decision;
    }
    if outcome.configured {
        let mut decision = run(IntentCheck::Flagged);
        decision.explanation = format!("intent checker unavailable: {}", outcome.reason);
        return decision;
    }
    provisional
}

pub(super) fn record_check(
    store: &Store,
    run_id: &str,
    outcome: &IntentOutcome,
    decision: &PolicyDecision,
    approval_id: Option<&str>,
) -> Result<(), String> {
    let (reason, event, vote) = match outcome.kind {
        IntentVoteKind::Allow => ("intent check", "intent_check_vote", "allow"),
        IntentVoteKind::Flag => ("intent flag", "intent_flag", "flag"),
        IntentVoteKind::Unavailable => (
            "intent check unavailable",
            "intent_check_unavailable",
            "unavailable",
        ),
    };
    let raw = Json::object(vec![
        ("event", Json::string(event)),
        ("vote", Json::string(vote)),
        ("reason", Json::string(&outcome.reason)),
        ("decision_id", Json::string(&decision.decision_id)),
        ("approval_id", Json::from(approval_id.map(str::to_string))),
        (
            "checker_provider",
            Json::from(outcome.checker_provider.clone()),
        ),
        ("checker_model", Json::from(outcome.checker_model.clone())),
        (
            "acting_provider",
            Json::from(outcome.acting_provider.clone()),
        ),
        ("acting_model", Json::from(outcome.acting_model.clone())),
        ("configured", Json::from(outcome.configured)),
    ]);
    store
        .append_unmapped(run_id, SOURCE, reason, raw)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn record_override(
    store: &Store,
    approval: &Approval,
    user_decision: &str,
    decided_by: &str,
) -> Result<(), String> {
    let Some(flag_reason) = &approval.intent_flag else {
        return Ok(());
    };
    let raw = Json::object(vec![
        ("event", Json::string("intent_override")),
        ("approval_id", Json::string(&approval.id)),
        ("decision_id", Json::from(approval.decision_id.clone())),
        ("user_decision", Json::string(user_decision)),
        ("decided_by", Json::string(decided_by)),
        ("flag_reason", Json::string(flag_reason)),
        ("action_class", Json::string(&approval.action_class)),
    ]);
    store
        .append_unmapped(&approval.run_id, SOURCE, "intent override", raw)
        .map(|_| ())
        .map_err(|error| error.to_string())
}
