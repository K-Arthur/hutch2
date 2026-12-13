//! The daemon's policy boundary: load the C2 policy file, turn an ACP
//! permission request into a policy check, persist the decision, and park
//! approvals in the append-only store.

pub mod bridge;
pub mod config;
mod projection;
pub mod queue;
mod spend;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hutch_policy::{
    CheckInput, Decision, PolicyDecision, ProfileLookup, RuleLookup, SpendSnapshot, check,
};

use crate::json::Json;
use crate::store::Store;
use crate::time::unix_millis;

pub use queue::{Approval, ApprovalState, PolicyQueue};

pub struct PolicyGate {
    store: Arc<Store>,
    files: config::PolicyFiles,
    queue: PolicyQueue,
    counter: AtomicU64,
}

pub enum GateOutcome {
    Immediate(PolicyDecision),
    Parked {
        decision: PolicyDecision,
        approval: Box<Approval>,
    },
}

impl PolicyGate {
    pub fn open(app_data: &Path, store: Arc<Store>) -> Self {
        let files = config::PolicyFiles::load(app_data);
        Self {
            queue: PolicyQueue::new(Arc::clone(&store)),
            store,
            files,
            counter: AtomicU64::new(1),
        }
    }

    pub fn files(&self) -> &config::PolicyFiles {
        &self.files
    }

    pub fn evaluate(
        &self,
        permission: &bridge::AcpPermission,
        run_id: &str,
        now: &str,
    ) -> Result<GateOutcome, String> {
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
        let request_id = self.next_id("policy-request");
        let decision_id = self.next_id("policy-decision");
        let workspace = self.files.workspace.to_string_lossy().to_string();
        let request = bridge::build_request(
            permission,
            &bridge::RequestFacts {
                run_id,
                session_id: run.session_id.as_deref(),
                bot_id: &run.bot_id,
                profile_id,
                prompt: &run.prompt,
                provider: run.provider.as_deref(),
                model: run.model.as_deref(),
                workspace: &workspace,
                cost_so_far: spend.run,
                policy_version: &self.files.config.version,
                now,
                request_id: &request_id,
                thread: None,
            },
        );
        let snapshot = SpendSnapshot {
            run: spend.run,
            day: spend.day,
            by_class: spend.by_class,
        };
        let decision = check(CheckInput {
            request: &request,
            config: &self.files.config,
            profile,
            standing_rule: RuleLookup::NotRequested,
            spend: &snapshot,
            now,
            decision_id: &decision_id,
        });
        self.record(run_id, &request, permission, decision, now)
    }

    fn record(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        permission: &bridge::AcpPermission,
        mut decision: PolicyDecision,
        now: &str,
    ) -> Result<GateOutcome, String> {
        let approval_id =
            (decision.decision == Decision::Park).then(|| self.next_id("hutch-approval"));
        decision.receipt.recorded = true;
        let sequence = self.persist_decision(run_id, &decision, approval_id.as_deref())?;
        decision.receipt.event_id = Some(format!("store-{sequence}"));
        match approval_id {
            None => Ok(GateOutcome::Immediate(decision)),
            Some(approval_id) => {
                let approval =
                    self.enqueue(run_id, request, permission, &decision, approval_id, now)?;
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
        decision: &PolicyDecision,
        approval_id: Option<&str>,
    ) -> Result<u64, String> {
        let raw = Json::object(vec![
            ("decision", bridge::decision_json(decision)),
            ("approval_id", Json::from(approval_id.map(str::to_string))),
        ]);
        let reason = format!(
            "policy {}: {}",
            decision.decision.as_str(),
            decision.reason_code.as_str()
        );
        let record = self
            .store
            .append_unmapped(run_id, "hutch:policy", &reason, raw)
            .map_err(|error| error.to_string())?;
        Ok(record.get("store_seq").and_then(Json::as_u64).unwrap_or(0))
    }

    fn enqueue(
        &self,
        run_id: &str,
        request: &hutch_policy::PolicyRequest,
        permission: &bridge::AcpPermission,
        decision: &PolicyDecision,
        approval_id: String,
        now: &str,
    ) -> Result<Approval, String> {
        let requirement = decision
            .approval
            .as_ref()
            .ok_or_else(|| "a park decision has no approval requirement".to_string())?;
        let options = requirement
            .options
            .iter()
            .map(|option| option.as_str().to_string())
            .collect();
        let command = if permission.summary_truncated {
            None
        } else if matches!(
            request.action.target.kind,
            hutch_policy::TargetKind::Command | hutch_policy::TargetKind::Url
        ) {
            Some(request.action.target.value.clone())
        } else {
            None
        };
        let park = queue::ParkRequest {
            approval_id: approval_id.clone(),
            run_id: run_id.to_string(),
            session_id: request.context.session_id.clone(),
            action_class: request.action.class.as_str().to_string(),
            action_tool: request.action.tool.clone(),
            target_kind: request.action.target.kind.as_str().to_string(),
            target_value: request.action.target.value.clone(),
            command,
            summary: permission.summary.clone(),
            summary_truncated: permission.summary_truncated,
            cost_so_far: request.context.cost_so_far,
            source_approval_id: permission.source_approval_id.clone(),
            correlated_tool_call_id: None,
            options,
            requested_at: now.to_string(),
            expires_at: requirement.expires_at.clone(),
            decision_id: decision.decision_id.clone(),
            policy_reason: decision.reason_code.as_str().to_string(),
        };
        self.queue.enqueue(park)
    }

    pub fn decide(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, String> {
        self.queue.decide(approval_id, decision, decided_by)
    }

    pub fn approvals(&self, state: Option<ApprovalState>) -> Result<Vec<Approval>, String> {
        self.queue.all(state)
    }

    pub fn wait_for(
        &self,
        approval_id: &str,
        ttl_seconds: u32,
        shutdown: &std::sync::atomic::AtomicBool,
    ) -> Result<Approval, String> {
        self.queue.wait_for(approval_id, ttl_seconds, shutdown)
    }

    fn next_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}-{}",
            unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        )
    }
}
