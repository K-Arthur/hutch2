use std::path::Path;

use hutch_policy::{
    Action, CheckInput, Decision, IntentCheck, PolicyDecision, ProfileLookup, ReasonCode,
    RuleLookup, SpendSnapshot, check,
};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, payload};

use super::{ActionProposal, GateOutcome, PolicyGate, bridge, queue, spend};

pub(super) struct RunContext {
    pub(super) prompt: String,
    pub(super) session_id: Option<String>,
    pub(super) bot_id: String,
    pub(super) profile_id: Option<String>,
    pub(super) provider: Option<String>,
    pub(super) model: Option<String>,
    pub(super) workspace: String,
    pub(super) spend: spend::SpendBook,
    pub(super) profile: ProfileLookup,
    pub(super) allowed_tools: Option<Vec<String>>,
    pub(super) request_id: String,
    pub(super) decision_id: String,
    pub(super) private: bool,
}

pub(super) struct ProposalMeta {
    pub(super) summary: String,
    pub(super) summary_truncated: bool,
    pub(super) source_approval_id: String,
    pub(super) correlated_tool_call_id: Option<String>,
}

impl PolicyGate {
    pub fn evaluate(
        &self,
        permission: &bridge::AcpPermission,
        run_id: &str,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let context = if self.private.is_private(run_id) {
            self.private_context(run_id, now, false)?
        } else {
            self.context(run_id, now, false)?
        };
        let action = bridge::action_from_permission(permission, &context.prompt);
        let meta = ProposalMeta {
            summary: permission.summary.clone(),
            summary_truncated: permission.summary_truncated,
            source_approval_id: permission.source_approval_id.clone(),
            correlated_tool_call_id: None,
        };
        self.evaluate_action_with(run_id, action, meta, context, now)
    }

    pub fn evaluate_action(
        &self,
        run_id: &str,
        proposal: &ActionProposal,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let context = if self.private.is_private(run_id) {
            self.private_context(run_id, now, true)?
        } else {
            self.context(run_id, now, true)?
        };
        let meta = ProposalMeta {
            summary: proposal.summary.clone(),
            summary_truncated: proposal.summary_truncated,
            source_approval_id: proposal.source_approval_id.clone(),
            correlated_tool_call_id: proposal.correlated_tool_call_id.clone(),
        };
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now)
    }

    fn context(&self, run_id: &str, now: &str, strict_tools: bool) -> Result<RunContext, String> {
        let detail = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
        let run = detail.run;
        let records = self.store.records().map_err(|error| error.to_string())?;
        let day = now.get(0..10).unwrap_or(now);
        let spend = spend::SpendBook::build(&records, run_id, day);
        let profile = self.files.profile_for_bot(&run.bot_id);
        let profile_id = match &profile {
            ProfileLookup::Present(profile) => Some(profile.id.clone()),
            _ => None,
        };
        let (workspace, allowed_tools) = if strict_tools {
            self.bot_scope_strict(&run.bot_id)?
        } else {
            self.bot_scope(&run.bot_id)?
        };
        Ok(RunContext {
            prompt: run.prompt,
            session_id: run.session_id,
            bot_id: run.bot_id,
            profile_id,
            provider: run.provider,
            model: run.model,
            workspace,
            spend,
            profile,
            allowed_tools,
            request_id: self.next_id("policy-request"),
            decision_id: self.next_id("policy-decision"),
            private: false,
        })
    }

    fn evaluate_action_with(
        &self,
        run_id: &str,
        action: Action,
        meta: ProposalMeta,
        context: RunContext,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let request = bridge::build_request_from_action(
            action,
            &bridge::RequestFacts {
                run_id,
                session_id: context.session_id.as_deref(),
                bot_id: &context.bot_id,
                profile_id: context.profile_id.clone(),
                prompt: &context.prompt,
                provider: context.provider.as_deref(),
                model: context.model.as_deref(),
                workspace: &context.workspace,
                cost_so_far: context.spend.run,
                policy_version: &self.files.config.version,
                now,
                request_id: &context.request_id,
                thread: None,
            },
        );
        let snapshot = SpendSnapshot {
            run: context.spend.run,
            day: context.spend.day,
            by_class: context.spend.by_class,
        };
        let standing_rule = match self.rules.matching_rule(&request, now) {
            Some(rule) => RuleLookup::found(rule),
            None => RuleLookup::NotRequested,
        };
        let decision = check(CheckInput {
            request: &request,
            config: &self.files.config,
            profile: context.profile,
            standing_rule,
            spend: &snapshot,
            now,
            decision_id: &context.decision_id,
            intent_check: IntentCheck::NotRun,
            allowed_tools: context.allowed_tools.as_deref(),
        });
        let outcome = if context.private {
            self.record_private(run_id, &request, &meta, decision, now)?
        } else {
            self.record(run_id, &request, &meta, decision, now)?
        };
        if !context.private {
            self.count_use(run_id, &outcome)?;
        }
        Ok(outcome)
    }

    pub(super) fn bot_scope(&self, bot_id: &str) -> Result<(String, Option<Vec<String>>), String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => (
                resolve_workspace(&self.app_data, &bot.workspace),
                Some(bot.tools),
            ),
            None => (self.files.workspace.to_string_lossy().to_string(), None),
        })
    }

    pub(super) fn bot_scope_strict(
        &self,
        bot_id: &str,
    ) -> Result<(String, Option<Vec<String>>), String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => (
                resolve_workspace(&self.app_data, &bot.workspace),
                Some(bot.tools),
            ),
            None => (
                self.files.workspace.to_string_lossy().to_string(),
                Some(Vec::new()),
            ),
        })
    }

    fn count_use(&self, run_id: &str, outcome: &GateOutcome) -> Result<(), String> {
        let GateOutcome::Immediate(decision) = outcome else {
            return Ok(());
        };
        if decision.decision != Decision::Allow
            || decision.reason_code != ReasonCode::AllowedByStandingRule
        {
            return Ok(());
        }
        let Some(rule_id) = &decision.matched_rule.id else {
            return Ok(());
        };
        self.rules
            .record_use(rule_id, run_id, &decision.decision_id)
    }

    fn record(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        mut decision: PolicyDecision,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let approval_id =
            (decision.decision == Decision::Park).then(|| self.next_id("hutch-approval"));
        decision.receipt.recorded = true;
        let sequence = self.persist_decision(
            run_id,
            request.context.session_id.as_deref(),
            &decision,
            approval_id.as_deref(),
        )?;
        decision.receipt.event_id = Some(format!("store-{sequence}"));
        match approval_id {
            None => Ok(GateOutcome::Immediate(decision)),
            Some(approval_id) => {
                let approval = self.enqueue(run_id, request, meta, &decision, approval_id, now)?;
                Ok(GateOutcome::Parked {
                    decision,
                    approval: Box::new(approval),
                })
            }
        }
    }

    fn persist_decision(
        &self,
        run_id: &str,
        session_id: Option<&str>,
        decision: &PolicyDecision,
        approval_id: Option<&str>,
    ) -> Result<u64, String> {
        let payload = payload::policy_decision(bridge::decision_json(decision), approval_id);
        let mut draft = RecordDraft::new(
            EventType::PolicyDecision,
            run_id,
            decision.decided_at.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = session_id {
            draft = draft.with_session(session_id);
        }
        let record = self
            .store
            .append(draft)
            .map_err(|error| error.to_string())?;
        Ok(record.get("store_seq").and_then(Json::as_u64).unwrap_or(0))
    }

    fn enqueue(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        decision: &PolicyDecision,
        approval_id: String,
        now: &str,
    ) -> Result<super::Approval, String> {
        let requirement = decision
            .approval
            .as_ref()
            .ok_or_else(|| "a park decision has no approval requirement".to_string())?;
        let options = requirement
            .options
            .iter()
            .map(|option| option.as_str().to_string())
            .collect();
        let command = command_for(request, meta.summary_truncated);
        let park = queue::ParkRequest {
            approval_id: approval_id.clone(),
            run_id: run_id.to_string(),
            session_id: request.context.session_id.clone(),
            action_class: request.action.class.as_str().to_string(),
            action_tool: request.action.tool.clone(),
            target_kind: request.action.target.kind.as_str().to_string(),
            target_value: request.action.target.value.clone(),
            command,
            summary: meta.summary.clone(),
            summary_truncated: meta.summary_truncated,
            cost_so_far: request.context.cost_so_far,
            source_approval_id: meta.source_approval_id.clone(),
            correlated_tool_call_id: meta.correlated_tool_call_id.clone(),
            options,
            requested_at: now.to_string(),
            expires_at: requirement.expires_at.clone(),
            decision_id: decision.decision_id.clone(),
            policy_reason: decision.reason_code.as_str().to_string(),
        };
        self.queue.enqueue(park)
    }
}

pub(super) fn command_for(
    request: &hutch_policy::PolicyRequest,
    truncated: bool,
) -> Option<String> {
    if truncated {
        return None;
    }
    matches!(
        request.action.target.kind,
        hutch_policy::TargetKind::Command | hutch_policy::TargetKind::Url
    )
    .then(|| request.action.target.value.clone())
}

fn resolve_workspace(app_data: &Path, workspace: &str) -> String {
    let path = Path::new(workspace);
    if path.is_absolute() {
        workspace.to_string()
    } else {
        app_data.join(path).to_string_lossy().to_string()
    }
}
