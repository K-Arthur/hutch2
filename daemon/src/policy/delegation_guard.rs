//! The delegation gate: decides every call of ZeroClaw's `delegate` tool.
//!
//! An agent may hand a sub-task only to an agent on its own delegate list,
//! to at most `MAX_FAN_OUT` agents at a time within one run, inside its turn
//! (no background tasks, so a cancel of the turn stops the delegate), and
//! never to an agent that could use a tool the delegating agent cannot. Any
//! of these failing denies with `denied_barred_class`; a call Hutch cannot
//! read is denied too. An allowed call is recorded as `delegation.started`.
//!
//! ZeroClaw's approval request carries only the tool name in `rawInput` and
//! the arguments as a `key: value, ...` summary (keys sorted, each value cut
//! at 80 characters). A key that appears twice, a cut list, or a value that
//! does not parse is refused rather than guessed at.

use hutch_policy::{
    Decision, MatchedRule, MatchedRuleKind, PolicyDecision, PolicyRequest, ReasonCode, Receipt,
};

use crate::bots::config::{BotConfig, load_optional};
use crate::json::{self, Json};
use crate::store::{EventType, RecordDraft, Source};

use super::PolicyGate;
use super::evaluate::RunContext;

/// Delegates one run may have working at once.
pub const MAX_FAN_OUT: usize = 3;
const KEYS: &[&str] = &[
    "action",
    "agent",
    "background",
    "context",
    "parallel",
    "prompt",
    "task_id",
    "agentic",
];

pub(super) const TOOL: &str = "delegate";

/// Which run, if any, an agent is answering: the supervisor's view, so a
/// delegate that is busy elsewhere is refused instead of mixed into two runs.
pub type AgentRuns = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the delegate call asks for, read from the approval summary.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DelegateCall {
    pub targets: Vec<String>,
}

impl PolicyGate {
    pub fn set_agent_runs(&self, lookup: Option<AgentRuns>) {
        if let Ok(mut guard) = self.agent_runs.lock() {
            *guard = lookup;
        }
    }

    fn agent_run(&self, agent: &str) -> Result<Option<String>, String> {
        let guard = self
            .agent_runs
            .lock()
            .map_err(|_| "the delegate check is unavailable".to_string())?;
        let lookup = guard.as_ref().ok_or_else(|| {
            "Hutch cannot see which agents are free, so it does not delegate".to_string()
        })?;
        Ok(lookup(agent))
    }

    /// `Some` for a `delegate` call: the decision, made here rather than by
    /// the permission profile, which knows nothing of delegate lists.
    pub(super) fn delegation_decision(
        &self,
        request: &PolicyRequest,
        context: &RunContext,
        summary: &str,
        run_id: &str,
        now: &str,
    ) -> Option<PolicyDecision> {
        if request.action.tool != TOOL {
            return None;
        }
        let verdict = if context.private {
            Err("a private run does not delegate".to_string())
        } else {
            parse_call(summary)
        }
        .and_then(|call| {
            self.check_call(&context.bot_id, &call, run_id)
                .map(|()| call)
        });
        let (decision, reason, explanation) = match &verdict {
            Ok(call) => (
                Decision::Allow,
                ReasonCode::AllowedByPermissionProfile,
                format!(
                    "{} may hand this to {} in bounded mode",
                    context.bot_id,
                    call.targets.join(", ")
                ),
            ),
            Err(why) => (Decision::Deny, ReasonCode::DeniedBarredClass, why.clone()),
        };
        let mut matched = MatchedRule::new(MatchedRuleKind::PermissionProfile);
        matched.id = Some(format!("bot-delegates:{}", context.bot_id));
        Some(PolicyDecision {
            decision_id: context.decision_id.clone(),
            request_id: request.request_id.clone(),
            decision,
            reason_code: reason,
            explanation,
            decided_at: now.to_string(),
            policy_version: context.files.config.version.clone(),
            matched_rule: matched,
            approval: None,
            effective_profile: None,
            receipt: Receipt::pending(),
        })
    }

    fn check_call(&self, bot_id: &str, call: &DelegateCall, run_id: &str) -> Result<(), String> {
        if call.targets.len() > MAX_FAN_OUT {
            return Err(format!(
                "a delegate call may reach at most {MAX_FAN_OUT} agents at once"
            ));
        }
        let parent = load_optional(&self.app_data, bot_id)?
            .ok_or_else(|| format!("{bot_id} has no config, so it has no delegates"))?;
        for target in &call.targets {
            check_target(&self.app_data, &parent, target)?;
            if self.agent_run(target)?.is_some_and(|other| other != run_id) {
                return Err(format!("{target} is answering another turn"));
            }
        }
        let open = self.open_delegations(run_id)?;
        if open + call.targets.len() > MAX_FAN_OUT {
            return Err(format!(
                "{open} delegates are already working in this turn; at most {MAX_FAN_OUT} may"
            ));
        }
        Ok(())
    }

    fn open_delegations(&self, run_id: &str) -> Result<usize, String> {
        let records = self
            .store
            .run_records(run_id)
            .map_err(|error| error.to_string())?;
        let mut open: Vec<(String, usize)> = Vec::new();
        for record in &records {
            let payload = record.get("payload");
            let call = payload
                .and_then(|p| p.get("approval_id"))
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            match record.get("type").and_then(Json::as_str) {
                Some("delegation.started") => {
                    let count = payload
                        .and_then(|p| p.get("delegate_agent_ids"))
                        .and_then(Json::as_array)
                        .map_or(1, |items| items.len());
                    open.push((call, count));
                }
                Some("delegation.ended") => open.retain(|(id, _)| *id != call),
                _ => {}
            }
        }
        Ok(open.iter().map(|(_, count)| count).sum())
    }

    /// Records an allowed delegate call; `delegation.ended` follows when the
    /// tool call finishes or the run ends.
    pub(super) fn record_delegation(
        &self,
        run_id: &str,
        context: &RunContext,
        decision: &PolicyDecision,
        approval_id: &str,
        summary: &str,
    ) -> Result<(), String> {
        let Ok(call) = parse_call(summary) else {
            return Ok(());
        };
        let payload = Json::object(vec![
            ("approval_id", Json::string(approval_id)),
            ("parent_agent_id", Json::string(&context.bot_id)),
            (
                "delegate_agent_ids",
                Json::Array(call.targets.iter().map(Json::string).collect()),
            ),
            ("mode", Json::string("bounded")),
            ("depth", Json::from(1u64)),
            ("decision_id", Json::string(&decision.decision_id)),
        ]);
        let mut draft = RecordDraft::new(
            EventType::DelegationStarted,
            run_id,
            decision.decided_at.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session) = &context.session_id {
            draft = draft.with_session(session);
        }
        self.store
            .append(draft)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn check_target(
    app_data: &std::path::Path,
    parent: &BotConfig,
    target: &str,
) -> Result<(), String> {
    if !parent.delegates.iter().any(|id| id == target) {
        return Err(format!("{target} is not one of {}'s delegates", parent.id));
    }
    if crate::bots::lifecycle::is_archived(app_data, target)? {
        return Err(format!("{target} is archived"));
    }
    let delegate =
        load_optional(app_data, target)?.ok_or_else(|| format!("{target} has no config"))?;
    if let Some(tool) = crate::bots::delegates::wider_tool(parent, &delegate) {
        return Err(format!(
            "{target} can use {tool}, which {} cannot; a delegate is never wider than the agent handing it work",
            parent.id
        ));
    }
    Ok(())
}

/// The agents an allowed delegate call reaches, read the same way the
/// decision read them.
pub fn delegate_targets(summary: &str) -> Option<Vec<String>> {
    parse_call(summary).ok().map(|call| call.targets)
}

/// Reads the delegate call from its approval summary.
pub(super) fn parse_call(summary: &str) -> Result<DelegateCall, String> {
    let fields = split_summary(summary)?;
    let field = |key: &str| {
        fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    if let Some(action) = field("action")
        && action != "delegate"
    {
        return Err(format!(
            "the delegate action {action} is off: Hutch allows only a direct delegate call"
        ));
    }
    if field("background").is_some_and(|value| value != "false") {
        return Err(
            "background delegation is off: a delegate works inside the turn, so cancelling the turn stops it"
                .to_string(),
        );
    }
    let targets = match (field("parallel"), field("agent")) {
        (Some(list), _) => parse_list(list)?,
        (None, Some(agent)) if !agent.trim().is_empty() => vec![agent.trim().to_string()],
        _ => return Err("the delegate call names no agent".to_string()),
    };
    if targets.is_empty() {
        return Err("the delegate call names no agent".to_string());
    }
    Ok(DelegateCall { targets })
}

fn parse_list(text: &str) -> Result<Vec<String>, String> {
    let unreadable = || "the delegate call's agent list could not be read in full".to_string();
    let value = json::parse(text.trim()).map_err(|_| unreadable())?;
    let items = value.as_array().ok_or_else(unreadable)?;
    items
        .iter()
        .map(|item| item.as_str().map(str::to_string).ok_or_else(unreadable))
        .collect()
}

/// `key: value` pairs in the order they appear. A known key twice, or text
/// before the first key, makes the summary unreadable.
fn split_summary(summary: &str) -> Result<Vec<(String, String)>, String> {
    let mut starts: Vec<(usize, &str)> = Vec::new();
    for key in KEYS {
        let marker = format!("{key}: ");
        let mut from = 0;
        while let Some(offset) = summary[from..].find(&marker) {
            let at = from + offset;
            if at == 0 || summary[..at].ends_with(", ") {
                starts.push((at, key));
            }
            from = at + marker.len();
        }
    }
    starts.sort();
    let unreadable =
        || "the delegate call could not be read; Hutch refuses what it cannot check".to_string();
    if starts.first().map(|(at, _)| *at) != Some(0) {
        return Err(unreadable());
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut fields = Vec::new();
    for (index, (at, key)) in starts.iter().enumerate() {
        if seen.contains(key) {
            return Err(unreadable());
        }
        seen.push(key);
        let value_start = at + key.len() + 2;
        let end = starts
            .get(index + 1)
            .map_or(summary.len(), |(next, _)| next - 2);
        fields.push((key.to_string(), summary[value_start..end].to_string()));
    }
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_call_names_its_agent() {
        assert_eq!(
            parse_call("agent: beta, prompt: say hello, please").map(|call| call.targets),
            Ok(vec!["beta".to_string()])
        );
        assert_eq!(
            parse_call(r#"agent: beta, parallel: ["beta","gamma"], prompt: go"#)
                .map(|call| call.targets),
            Ok(vec!["beta".to_string(), "gamma".to_string()])
        );
    }

    #[test]
    fn background_task_actions_and_unreadable_calls_are_refused() {
        assert!(parse_call("agent: beta, background: true, prompt: go").is_err());
        assert!(parse_call("action: check_result, task_id: t-1").is_err());
        assert!(parse_call(r#"agent: beta, parallel: ["beta","gam…, prompt: go"#).is_err());
        assert!(
            parse_call("agent: beta, prompt: also agent: evil, agent: evil").is_err(),
            "a key twice is refused"
        );
        assert!(parse_call("prompt: nobody named").is_err());
        assert!(parse_call("free text").is_err());
    }
}
