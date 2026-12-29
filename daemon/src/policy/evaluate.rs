use std::path::Path;
use std::sync::Arc;

use hutch_policy::{
    Action, CheckInput, Decision, IntentCheck, PolicyDecision, ProfileLookup, ReasonCode,
    RuleLookup, SpendSnapshot, check,
};

use crate::json::Json;

use super::{ActionProposal, GateOutcome, PolicyGate, bridge, config::PolicyFiles, intent, spend};

pub(super) struct RunContext {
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
    pub(super) stated_intent: String,
    pub(super) channel: Option<intent::ChannelOrigin>,
    pub(super) files: Arc<PolicyFiles>,
}

pub(super) struct ProposalMeta {
    pub(super) summary: String,
    pub(super) summary_truncated: bool,
    pub(super) source_approval_id: String,
    pub(super) correlated_tool_call_id: Option<String>,
    pub(super) command: Option<String>,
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
        let action = bridge::action_from_permission(permission, &context.stated_intent);
        let meta = ProposalMeta {
            summary: permission.summary.clone(),
            summary_truncated: permission.summary_truncated,
            source_approval_id: permission.source_approval_id.clone(),
            correlated_tool_call_id: None,
            command: None,
        };
        self.evaluate_action_with(run_id, action, meta, context, now)
    }

    /// Evaluates an action proposed by a coding engine in an explicit
    /// workspace. Coding workspaces are not bots, so the bot tool allowlist is
    /// not applied; the workspace boundary, allowlists, caps, standing rules
    /// and approval queue all still decide exactly as for an ordinary run.
    pub fn evaluate_coding_action(
        &self,
        run_id: &str,
        workspace: &std::path::Path,
        proposal: &ActionProposal,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let mut context = self.context(run_id, now, true)?;
        context.workspace = workspace.to_string_lossy().to_string();
        context.allowed_tools = None;
        let meta = ProposalMeta {
            summary: proposal.summary.clone(),
            summary_truncated: proposal.summary_truncated,
            source_approval_id: proposal.source_approval_id.clone(),
            correlated_tool_call_id: proposal.correlated_tool_call_id.clone(),
            command: None,
        };
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now)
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
            command: None,
        };
        self.evaluate_action_with(run_id, proposal.action.clone(), meta, context, now)
    }

    pub(super) fn context(
        &self,
        run_id: &str,
        now: &str,
        strict_tools: bool,
    ) -> Result<RunContext, String> {
        let detail = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
        let origin_ref = detail
            .events
            .iter()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("run.started"))
            .and_then(|event| event.get("source"))
            .and_then(|source| source.get("ref"))
            .and_then(Json::as_str)
            .map(str::to_string);
        let run = detail.run;
        let records = self.store.records().map_err(|error| error.to_string())?;
        let day = now.get(0..10).unwrap_or(now);
        let spend = spend::SpendBook::build(&records, run_id, day);
        let files = self.files();
        let profile = files.profile_for_bot(&run.bot_id);
        let profile_id = match &profile {
            ProfileLookup::Present(profile) => Some(profile.id.clone()),
            _ => None,
        };
        let (workspace, allowed_tools) = if strict_tools {
            self.bot_scope_strict(&run.bot_id, &files)?
        } else {
            self.bot_scope(&run.bot_id, &files)?
        };
        let stated_intent = self.run_intent(&run.bot_id, &run.prompt, origin_ref.as_deref());
        let channel = intent::channel_origin(&records, run_id);
        Ok(RunContext {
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
            stated_intent,
            channel,
            files,
        })
    }

    /// A group turn's prompt holds other agents' words; its intent is the
    /// person's message that started the turn, and nothing an agent wrote.
    fn run_intent(&self, bot_id: &str, prompt: &str, origin_ref: Option<&str>) -> String {
        match origin_ref.and_then(|origin| crate::conversations::stated_intent(&self.store, origin))
        {
            Some(intent) => intent,
            None => intent::stated_intent(&self.app_data, bot_id, prompt, origin_ref),
        }
    }

    fn evaluate_action_with(
        &self,
        run_id: &str,
        action: Action,
        meta: ProposalMeta,
        context: RunContext,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let request = self.policy_request(run_id, action, &context, now);
        let snapshot = SpendSnapshot {
            run: context.spend.run,
            day: context.spend.day,
            by_class: context.spend.by_class.clone(),
        };
        let (decision, intent_outcome) = if let Some(decided) =
            self.delegation_decision(&request, &context, &meta.summary, run_id, now)
        {
            (decided, None)
        } else if let Some(deny) =
            super::proposal_guard::protected_write_decision(self, &request, &context, now)
        {
            (deny, None)
        } else {
            self.checked_decision(run_id, &request, &meta, &context, &snapshot, now)
        };
        let delegated = (request.action.tool == super::delegation_guard::TOOL
            && decision.decision == hutch_policy::Decision::Allow)
            .then(|| decision.clone());
        let outcome = if context.private {
            self.record_private(run_id, &request, &meta, decision, now)?
        } else {
            self.record(
                run_id,
                &request,
                &meta,
                decision,
                now,
                intent_outcome.as_ref(),
            )?
        };
        if !context.private {
            self.count_use(run_id, &outcome)?;
        }
        if let Some(decision) = delegated {
            self.record_delegation(
                run_id,
                &context,
                &decision,
                &meta.source_approval_id,
                &meta.summary,
            )?;
        }
        Ok(outcome)
    }

    pub(super) fn policy_request(
        &self,
        run_id: &str,
        mut action: Action,
        context: &RunContext,
        now: &str,
    ) -> hutch_policy::PolicyRequest {
        intent::prepare_send(&mut action, context.channel.as_ref());
        action.intent = context.stated_intent.clone();
        let thread = intent::send_thread(
            &action,
            context.channel.as_ref(),
            self.rules.list().as_slice(),
            now,
        );
        bridge::build_request_from_action(
            action,
            &bridge::RequestFacts {
                run_id,
                session_id: context.session_id.as_deref(),
                bot_id: &context.bot_id,
                profile_id: context.profile_id.clone(),
                prompt: &context.stated_intent,
                provider: context.provider.as_deref(),
                model: context.model.as_deref(),
                workspace: &context.workspace,
                cost_so_far: context.spend.run,
                policy_version: &context.files.config.version,
                now,
                request_id: &context.request_id,
                thread,
            },
        )
    }

    fn checked_decision(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        meta: &ProposalMeta,
        context: &RunContext,
        snapshot: &SpendSnapshot,
        now: &str,
    ) -> (PolicyDecision, Option<intent::IntentOutcome>) {
        let consequential = request.action.class.is_consequential();
        if context.private {
            let provisional =
                self.run_intent_check(request, context, snapshot, now, IntentCheck::NotRun);
            return (provisional, None);
        }
        let mark = if consequential {
            IntentCheck::Passed
        } else {
            IntentCheck::NotRun
        };
        let provisional = self.run_intent_check(request, context, snapshot, now, mark);
        if !consequential || provisional.decision == Decision::Deny {
            return (provisional, None);
        }
        let content = request
            .action
            .content_summary
            .clone()
            .unwrap_or_else(|| meta.summary.clone());
        let outcome = intent::run_checker(self, run_id, context, &request.action, &content);
        let decision = intent::resolve_decision(provisional, &outcome, &request.action, |mark| {
            self.run_intent_check(request, context, snapshot, now, mark)
        });
        (decision, Some(outcome))
    }

    fn run_intent_check(
        &self,
        request: &hutch_policy::PolicyRequest,
        context: &RunContext,
        snapshot: &SpendSnapshot,
        now: &str,
        intent_check: IntentCheck,
    ) -> PolicyDecision {
        let standing_rule = match self.rules.matching_rule(request, now) {
            Some(rule) => RuleLookup::found(rule),
            None => RuleLookup::NotRequested,
        };
        check(CheckInput {
            request,
            config: &context.files.config,
            profile: context.profile.clone(),
            standing_rule,
            spend: snapshot,
            now,
            decision_id: &context.decision_id,
            intent_check,
            allowed_tools: context.allowed_tools.as_deref(),
        })
    }

    pub(super) fn bot_scope(
        &self,
        bot_id: &str,
        files: &PolicyFiles,
    ) -> Result<(String, Option<Vec<String>>), String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => (
                resolve_workspace(&self.app_data, &bot.workspace),
                Some(bot.tools),
            ),
            None => (files.workspace.to_string_lossy().to_string(), None),
        })
    }

    pub(super) fn bot_scope_strict(
        &self,
        bot_id: &str,
        files: &PolicyFiles,
    ) -> Result<(String, Option<Vec<String>>), String> {
        let bot = crate::bots::config::load_optional(&self.app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?;
        Ok(match bot {
            Some(bot) => (
                resolve_workspace(&self.app_data, &bot.workspace),
                Some(bot.tools),
            ),
            None => (
                files.workspace.to_string_lossy().to_string(),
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
