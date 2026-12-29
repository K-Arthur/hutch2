mod cost;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use hutch_policy::{Action, Decision, PolicyDecision, ReasonCode};

use crate::json::Json;
use crate::policy::{ActionProposal, ApprovalState, GateOutcome, PolicyGate};
use crate::provider::multimodal::ContentBlock;
use crate::store::{EventType, RecordDraft, Source, Store, payload};
use crate::time::{now_rfc3339, unix_millis};

pub struct ToolHost {
    pub(super) store: Arc<Store>,
    pub(super) gate: Arc<PolicyGate>,
    counter: AtomicU64,
}

fn proposal_for(call: &ProposedCall) -> ActionProposal {
    ActionProposal {
        action: call.action.clone(),
        summary: call.summary.clone(),
        summary_truncated: false,
        source_approval_id: call.tool_call_id.clone(),
        correlated_tool_call_id: Some(call.tool_call_id.clone()),
    }
}

pub struct ProposedCall {
    pub run_id: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub source_ref: String,
    pub raw_input: Json,
    pub action: Action,
    pub summary: String,
    pub receipt_target: String,
}

pub struct ToolExecution {
    pub output: String,
    pub content: Vec<ContentBlock>,
    pub status: &'static str,
    pub command: Option<String>,
    pub target: Option<String>,
    pub costs: Vec<ToolCost>,
}

pub struct ToolCost {
    pub model: String,
    pub provider: String,
    pub serving_endpoint: Option<String>,
    pub known_usd: Option<f64>,
    pub provider_cost_usd: Option<f64>,
}

#[derive(Debug)]
pub struct CallResult {
    pub tool_call_id: String,
    pub decision: Decision,
    pub reason_code: ReasonCode,
    pub approval_id: Option<String>,
    pub receipt: Option<payload::Receipt>,
    pub output: Option<String>,
    pub content: Vec<ContentBlock>,
    pub executed: bool,
}

impl CallResult {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("tool_call_id", Json::string(&self.tool_call_id)),
            ("decision", Json::string(self.decision.as_str())),
            ("reason_code", Json::string(self.reason_code.as_str())),
            ("approval_id", Json::from(self.approval_id.clone())),
            ("executed", Json::from(self.executed)),
            ("output", Json::from(self.output.clone())),
        ])
    }
}

impl ToolHost {
    pub fn new(store: Arc<Store>, gate: Arc<PolicyGate>) -> Self {
        Self {
            store,
            gate,
            counter: AtomicU64::new(1),
        }
    }

    pub fn mint_call_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}-{}",
            unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        )
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn gate(&self) -> &Arc<PolicyGate> {
        &self.gate
    }

    pub fn run<F>(&self, call: &ProposedCall, executor: F) -> Result<CallResult, String>
    where
        F: FnOnce() -> Result<ToolExecution, String>,
    {
        self.run_guarded(call, || Ok(()), executor)
    }

    /// Like `run`, and when a parked call was approved by a person, checks
    /// `revalidate` before running it. A call whose target changed while it
    /// waited is refused, never run against the new target.
    pub fn run_guarded<G, F>(
        &self,
        call: &ProposedCall,
        revalidate: G,
        executor: F,
    ) -> Result<CallResult, String>
    where
        G: FnOnce() -> Result<(), String>,
        F: FnOnce() -> Result<ToolExecution, String>,
    {
        self.run_guarded_previewed(call, revalidate, executor, || None)
    }

    /// As `run_guarded`, with `prepare` called once when the gate parks the
    /// action (never in a private run), so the approval record can carry a
    /// computer payload and picture id.
    pub fn run_guarded_previewed<G, F, P>(
        &self,
        call: &ProposedCall,
        revalidate: G,
        executor: F,
        prepare: P,
    ) -> Result<CallResult, String>
    where
        G: FnOnce() -> Result<(), String>,
        F: FnOnce() -> Result<ToolExecution, String>,
        P: FnOnce() -> Option<Json>,
    {
        let now = now_rfc3339();
        self.record_proposal(call, &now)?;
        if let Some(reason) = crate::policy::carve_out::sensitive_class_refusal(call.action.class) {
            return self.deny_with(
                call,
                Decision::Deny,
                ReasonCode::DeniedBarredClass,
                None,
                &now,
                reason.to_string(),
            );
        }
        let proposal = proposal_for(call);
        let outcome =
            self.gate
                .evaluate_action_previewed(&call.run_id, &proposal, &now, prepare)?;
        let mut executor = Some(executor);
        match outcome {
            GateOutcome::Immediate(decision) if decision.decision == Decision::Allow => {
                let executor = executor.take().ok_or("executor missing")?;
                self.execute(call, &decision, None, &now, executor)
            }
            GateOutcome::Immediate(decision) => {
                self.deny(call, &decision, None, &now, decision.explanation.clone())
            }
            GateOutcome::Parked { decision, approval } => {
                self.complete_parked(call, &decision, &approval, revalidate, executor, &now)
            }
        }
    }

    fn complete_parked<G, F>(
        &self,
        call: &ProposedCall,
        decision: &PolicyDecision,
        approval: &crate::policy::Approval,
        revalidate: G,
        executor: Option<F>,
        now: &str,
    ) -> Result<CallResult, String>
    where
        G: FnOnce() -> Result<(), String>,
        F: FnOnce() -> Result<ToolExecution, String>,
    {
        let decided = self.wait_for(approval, decision)?;
        if decided.state == ApprovalState::Approved {
            if let Err(reason) = revalidate() {
                return self.deny_with(
                    call,
                    Decision::Deny,
                    ReasonCode::DeniedInvalidRequest,
                    Some(&decided.id),
                    now,
                    format!("approval {} is stale: {reason}", decided.id),
                );
            }
            let executor = executor.ok_or("executor missing")?;
            return self.execute(call, decision, Some(&decided.id), now, executor);
        }
        let reason = format!(
            "approval {} ended as {}; the tool did not run",
            decided.id,
            decided.state.as_str()
        );
        self.deny(call, decision, Some(&decided.id), now, reason)
    }

    fn record_proposal(&self, call: &ProposedCall, now: &str) -> Result<(), String> {
        let payload = payload::tool_proposed(&payload::ToolProposed {
            tool_call_id: &call.tool_call_id,
            tool_name: &call.tool_name,
            raw_input: call.raw_input.clone(),
            status: "pending",
            approval_id: None,
            proposed_at: now,
        });
        self.store
            .append(RecordDraft::new(
                EventType::ToolProposed,
                &call.run_id,
                now,
                Source::hutch(&call.source_ref),
                payload,
            ))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn wait_for(
        &self,
        approval: &crate::policy::Approval,
        decision: &PolicyDecision,
    ) -> Result<crate::policy::Approval, String> {
        let ttl = decision
            .approval
            .as_ref()
            .map(|requirement| requirement.park_ttl_seconds)
            .unwrap_or(300);
        let shutdown = AtomicBool::new(false);
        self.gate.wait_for(&approval.id, ttl, &shutdown)
    }

    fn execute<F>(
        &self,
        call: &ProposedCall,
        decision: &PolicyDecision,
        approval_id: Option<&str>,
        now: &str,
        executor: F,
    ) -> Result<CallResult, String>
    where
        F: FnOnce() -> Result<ToolExecution, String>,
    {
        let mut execution = match executor() {
            Ok(execution) => execution,
            Err(error) => ToolExecution {
                output: error,
                content: Vec::new(),
                status: "failed",
                command: None,
                target: None,
                costs: Vec::new(),
            },
        };
        execution.output = self.gate.scrubber().scrub_text(&execution.output);
        execution.content = execution
            .content
            .into_iter()
            .map(|block| match block {
                ContentBlock::Text(text) => {
                    ContentBlock::Text(self.gate.scrubber().scrub_text(&text))
                }
                other => other,
            })
            .collect();
        let receipt = self.append_execution(call, &execution, approval_id, now)?;
        for (index, item) in execution.costs.iter().enumerate() {
            self.record_root_cost(
                &call.run_id,
                &call.tool_call_id,
                &call.source_ref,
                index,
                item,
                now,
            )?;
        }
        Ok(CallResult {
            tool_call_id: call.tool_call_id.clone(),
            decision: decision.decision,
            reason_code: decision.reason_code,
            approval_id: approval_id.map(str::to_string),
            receipt: Some(receipt),
            output: Some(execution.output),
            content: execution.content,
            executed: execution.status == "completed",
        })
    }

    fn append_execution(
        &self,
        call: &ProposedCall,
        execution: &ToolExecution,
        approval_id: Option<&str>,
        now: &str,
    ) -> Result<payload::Receipt, String> {
        let status = if execution.status == "failed" {
            "failed"
        } else {
            "completed"
        };
        let outcome = if status == "failed" {
            "failed"
        } else {
            "executed"
        };
        let target = execution
            .target
            .clone()
            .unwrap_or_else(|| call.receipt_target.clone());
        let receipt = payload::Receipt {
            receipt_id: format!("receipt-{}", call.tool_call_id),
            kind: "execution".to_string(),
            tool_call_id: call.tool_call_id.clone(),
            approval_id: approval_id.map(str::to_string),
            outcome: outcome.to_string(),
            command: execution.command.clone(),
            target: Some(target),
            output: Some(execution.output.clone()),
            output_truncated: false,
            recorded_at: now.to_string(),
            source_form: "embedded".to_string(),
        };
        let payload = payload::tool_executed(&payload::ToolExecuted {
            tool_call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            status: status.to_string(),
            started_at: now.to_string(),
            ended_at: now.to_string(),
            output: Some(execution.output.clone()),
            output_truncated: false,
            receipt: receipt.clone(),
        });
        self.store
            .append(RecordDraft::new(
                EventType::ToolExecuted,
                &call.run_id,
                now,
                Source::hutch(&call.source_ref),
                payload,
            ))
            .map_err(|error| error.to_string())?;
        Ok(receipt)
    }

    fn deny(
        &self,
        call: &ProposedCall,
        decision: &PolicyDecision,
        approval_id: Option<&str>,
        now: &str,
        reason: String,
    ) -> Result<CallResult, String> {
        self.deny_with(
            call,
            decision.decision,
            decision.reason_code,
            approval_id,
            now,
            reason,
        )
    }

    fn deny_with(
        &self,
        call: &ProposedCall,
        decision: Decision,
        reason_code: ReasonCode,
        approval_id: Option<&str>,
        now: &str,
        reason: String,
    ) -> Result<CallResult, String> {
        let reason = self.gate.scrubber().scrub_text(&reason);
        let command = match call.action.target.kind {
            hutch_policy::TargetKind::Command => Some(call.action.target.value.clone()),
            _ => None,
        };
        let receipt = cost::denial_receipt(
            &call.tool_call_id,
            approval_id,
            command.as_deref(),
            Some(&call.receipt_target),
            Some(&reason),
            now,
        );
        self.store
            .append(RecordDraft::new(
                EventType::ReceiptStored,
                &call.run_id,
                now,
                Source::hutch(&call.source_ref),
                payload::receipt_stored(&receipt),
            ))
            .map_err(|error| error.to_string())?;
        Ok(CallResult {
            tool_call_id: call.tool_call_id.clone(),
            decision,
            reason_code,
            approval_id: approval_id.map(str::to_string),
            receipt: Some(receipt),
            output: Some(reason),
            content: Vec::new(),
            executed: false,
        })
    }
}
