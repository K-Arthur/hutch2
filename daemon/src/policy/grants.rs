//! Run-scoped computer site grants (`allow_run`): one site, one action class,
//! one run. Never a standing rule, never wider than the run, ended when the
//! run ends or the person ends it.

use std::collections::HashMap;

use hutch_policy::{
    Decision, MatchedRule, MatchedRuleKind, PolicyDecision, ReasonCode, Receipt, Scope, ScopeKind,
};

use crate::json::Json;
use crate::time::now_rfc3339;

#[derive(Clone, Debug)]
pub(crate) struct RunGrant {
    pub run_id: String,
    pub bot_id: String,
    pub action_class: String,
    pub domain: String,
    pub granted_at: String,
}

impl RunGrant {
    pub(crate) fn to_json(&self) -> Json {
        Json::object(vec![
            ("run_id", Json::string(&self.run_id)),
            ("bot_id", Json::string(&self.bot_id)),
            ("action_class", Json::string(&self.action_class)),
            ("domain", Json::string(&self.domain)),
            ("granted_at", Json::string(&self.granted_at)),
        ])
    }
}

pub fn list(grants: &std::sync::Mutex<HashMap<String, RunGrant>>) -> Vec<Json> {
    let guard = grants
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut items: Vec<&RunGrant> = guard.values().collect();
    items.sort_by(|left, right| left.run_id.cmp(&right.run_id));
    items.into_iter().map(RunGrant::to_json).collect()
}

pub fn end(grants: &std::sync::Mutex<HashMap<String, RunGrant>>, run_id: &str) -> bool {
    grants
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(run_id)
        .is_some()
}

pub fn clear_run(grants: &std::sync::Mutex<HashMap<String, RunGrant>>, run_id: &str) {
    grants
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(run_id);
}

pub fn end_all(grants: &std::sync::Mutex<HashMap<String, RunGrant>>) {
    grants
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

pub fn clear_terminal(grants: &std::sync::Mutex<HashMap<String, RunGrant>>, terminal: &[String]) {
    let mut guard = grants
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.retain(|run_id, _| !terminal.contains(run_id));
}

/// A compact decision when a live run grant covers this computer action.
/// Only the browser tool path and its one granted action class match; send,
/// pay, sign and delete never do.
pub(crate) fn decision_for(
    grant: Option<RunGrant>,
    request: &hutch_policy::PolicyRequest,
    context: &super::evaluate::RunContext,
    now: &str,
) -> Option<PolicyDecision> {
    let grant = grant?;
    if context.private || !request.action.tool.starts_with("hutch.computer_") {
        return None;
    }
    if grant.run_id != request.context.run_id
        || grant.action_class != "network"
        || request.action.class.as_str() != "network"
        || grant.action_class != request.action.class.as_str()
    {
        return None;
    }
    let host = crate::computer::page::web_url(&request.action.target.value)
        .ok()?
        .host;
    if host != grant.domain {
        return None;
    }
    Some(PolicyDecision {
        decision_id: context.decision_id.clone(),
        request_id: context.request_id.clone(),
        decision: Decision::Allow,
        reason_code: ReasonCode::AllowedByAllowlist,
        explanation: format!(
            "allowed on {} for this run only (grant {}); it ends when the run ends",
            grant.domain, grant.run_id
        ),
        decided_at: now.to_string(),
        policy_version: context.files.config.version.clone(),
        matched_rule: MatchedRule::new(MatchedRuleKind::Allowlist)
            .with_id("run-grant")
            .with_scope(Scope {
                kind: ScopeKind::Domain,
                value: grant.domain,
            }),
        approval: None,
        effective_profile: None,
        receipt: Receipt::pending(),
    })
}

pub(crate) fn new_grant(run_id: &str, bot_id: &str, action_class: &str, domain: &str) -> RunGrant {
    RunGrant {
        run_id: run_id.to_string(),
        bot_id: bot_id.to_string(),
        action_class: action_class.to_string(),
        domain: domain.to_string(),
        granted_at: now_rfc3339(),
    }
}
