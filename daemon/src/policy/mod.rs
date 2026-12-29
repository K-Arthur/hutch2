//! The daemon's policy boundary: load the C2 policy file, turn an ACP
//! permission request into a policy check, persist the decision, park
//! approvals in the append-only store, and own standing rules.

pub mod bridge;
pub mod carve_out;
pub mod config;
mod decide;
mod decide_grants;
mod delegation_guard;
pub mod direct;
pub use delegation_guard::{AgentRuns, MAX_FAN_OUT, delegate_targets};
mod evaluate;
mod evaluate_preview;
mod evaluate_record;
mod grants;
mod intent;
mod private;
pub(crate) mod projection;
mod proof;
mod proposal;
mod proposal_guard;
pub mod queue;
mod rule_audit;
pub mod rules;
mod scope;
pub(crate) mod snapshot;
pub(crate) mod spend;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hutch_policy::is_expired;

use crate::json::Json;
use crate::provider::{CredentialStore, HttpTransport, Router, SystemCredentials, SystemHttp};
use crate::scrub::SecretScrubber;
use crate::store::Store;
use crate::time::unix_millis;

pub use queue::{Approval, ApprovalState, PolicyQueue};
pub use rule_audit::{RuleAudit, audit_standing_rules};
pub use rules::{RuleError, RulePatch, RuleSpec, RuleStore, RuleView, SendExceptionSpec};

pub(crate) fn project_approvals(records: &[crate::json::Json], now: &str) -> Vec<Approval> {
    projection::project_approvals(records, now)
}

pub struct PolicyGate {
    app_data: PathBuf,
    store: Arc<Store>,
    files: Arc<snapshot::PolicySnapshot>,
    queue: PolicyQueue,
    rules: RuleStore,
    private: Arc<crate::private::PrivateRuns>,
    checker: Router,
    scrub: Arc<SecretScrubber>,
    counter: AtomicU64,
    park_hook: Mutex<Option<proof::ParkHook>>,
    agent_runs: Mutex<Option<delegation_guard::AgentRuns>>,
    run_grants: Mutex<HashMap<String, grants::RunGrant>>,
    decision: Mutex<()>,
}

pub enum GateOutcome {
    Immediate(hutch_policy::PolicyDecision),
    Parked {
        decision: hutch_policy::PolicyDecision,
        approval: Box<Approval>,
    },
}

#[derive(Clone, Debug)]
pub struct ActionProposal {
    pub action: hutch_policy::Action,
    pub summary: String,
    pub summary_truncated: bool,
    pub source_approval_id: String,
    pub correlated_tool_call_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GateError {
    pub code: &'static str,
    pub message: String,
}

impl GateError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<RuleError> for GateError {
    fn from(error: RuleError) -> Self {
        Self {
            code: error.code,
            message: error.message,
        }
    }
}

impl PolicyGate {
    pub fn open(app_data: &Path, store: Arc<Store>) -> Result<Self, String> {
        Self::open_with_private(
            app_data,
            store,
            Arc::new(crate::private::PrivateRuns::new()),
        )
    }

    pub fn open_with_private(
        app_data: &Path,
        store: Arc<Store>,
        private: Arc<crate::private::PrivateRuns>,
    ) -> Result<Self, String> {
        Self::open_with_checker(
            app_data,
            store,
            private,
            Arc::new(SystemHttp),
            Arc::new(SystemCredentials::for_app_data(app_data)),
        )
    }

    pub fn open_with_checker(
        app_data: &Path,
        store: Arc<Store>,
        private: Arc<crate::private::PrivateRuns>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Result<Self, String> {
        let files = snapshot::PolicySnapshot::load(app_data);
        let rules = RuleStore::open(Arc::clone(&store))?;
        let scrub = Arc::new(SecretScrubber::new(app_data, Arc::clone(&credentials)));
        let checker = Router::with_policy(
            app_data.to_path_buf(),
            Arc::clone(&store),
            transport,
            credentials,
            Arc::clone(&files),
        );
        let gate = Self {
            app_data: app_data.to_path_buf(),
            queue: PolicyQueue::new(Arc::clone(&store)),
            store,
            files,
            rules,
            private,
            checker,
            scrub,
            counter: AtomicU64::new(1),
            park_hook: Mutex::new(None),
            agent_runs: Mutex::new(None),
            run_grants: Mutex::new(HashMap::new()),
            decision: Mutex::new(()),
        };
        gate.reconcile(&crate::time::now_rfc3339())?;
        Ok(gate)
    }

    /// Current immutable policy snapshot. A decision clones this once at its
    /// start, so a reload never changes the policy under an in-flight check.
    pub fn files(&self) -> Arc<config::PolicyFiles> {
        self.files.files()
    }

    /// Reload policy files from disk and swap the snapshot. Pending approvals
    /// and in-flight decisions keep their own references; the next decision
    /// sees the new policy.
    pub fn reload(&self) -> Arc<config::PolicyFiles> {
        self.files.reload()
    }

    /// Shared policy snapshot used by daemon read routes and the provider
    /// router so a reload reaches them too.
    pub(crate) fn snapshot(&self) -> Arc<snapshot::PolicySnapshot> {
        Arc::clone(&self.files)
    }

    pub fn rules(&self) -> &RuleStore {
        &self.rules
    }

    /// The shared post-execution secret scrubber for this daemon's gate.
    pub fn scrubber(&self) -> Arc<SecretScrubber> {
        Arc::clone(&self.scrub)
    }

    /// Whether `run_id` names a live private run in this gate's registry.
    pub fn is_private_run(&self, run_id: &str) -> bool {
        self.private.is_private(run_id) || carve_out::is_private_run_id(run_id)
    }

    pub fn approvals(&self, state: Option<ApprovalState>) -> Result<Vec<Approval>, String> {
        self.reconcile(&crate::time::now_rfc3339())?;
        let mut approvals = self.queue.all(state)?;
        approvals.extend(self.private.approvals(state));
        approvals.sort_by(|left, right| left.requested_at.cmp(&right.requested_at));
        Ok(approvals)
    }

    /// Look up one approval without listing every approval. Reconcile still
    /// runs for pending candidates and proposal dispositions only.
    pub fn approval(&self, approval_id: &str) -> Result<Option<Approval>, String> {
        self.reconcile(&crate::time::now_rfc3339())?;
        if let Some(approval) = self.private.approval(approval_id) {
            return Ok(Some(approval));
        }
        self.queue.get(approval_id)
    }

    /// Notification tokens for queue and private approval changes.
    pub fn approval_generation(&self) -> (u64, u64) {
        (self.queue.generation(), self.private.approval_generation())
    }

    /// Block until an approval change is signalled or `timeout` elapses.
    pub fn wait_for_approval_change(&self, approval_id: &str, seen: (u64, u64), timeout: Duration) {
        if self.private.has_approval(approval_id) {
            self.private.wait_for_approval_change(seen.1, timeout);
        } else {
            self.queue.wait_for_change(seen.0, timeout);
        }
    }

    /// Block until any queued (non-private) approval changes or timeout.
    pub fn wait_for_any_approval_change(&self, seen: (u64, u64), timeout: Duration) {
        self.queue.wait_for_change(seen.0, timeout);
    }

    pub fn wait_for(
        &self,
        approval_id: &str,
        ttl_seconds: u32,
        shutdown: &std::sync::atomic::AtomicBool,
    ) -> Result<Approval, String> {
        if self.private.has_approval(approval_id) {
            return self.private.wait_for(approval_id, ttl_seconds, shutdown);
        }
        let approval = self.queue.wait_for(approval_id, ttl_seconds, shutdown)?;
        if approval.is_proposal()
            && matches!(
                approval.state,
                ApprovalState::Expired | ApprovalState::Withdrawn
            )
        {
            let reason = if approval.state == ApprovalState::Expired {
                "approval timeout; fail closed"
            } else {
                "run ended before a decision"
            };
            crate::proposals::records::dispose_for_approval(
                &self.store,
                &approval,
                approval.state.as_str(),
                reason,
            )?;
        }
        Ok(approval)
    }

    /// Active `allow_run` computer site grants, one per live run.
    pub fn run_grants(&self) -> Vec<Json> {
        let ended: Vec<String> = self
            .run_grants
            .lock()
            .map(|map| {
                map.keys()
                    .filter(|run_id| self.store.run_terminal(run_id) != Some(false))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !ended.is_empty() {
            grants::clear_terminal(&self.run_grants, &ended);
        }
        grants::list(&self.run_grants)
    }

    /// Ends one run's site grant; false when it was not active.
    pub fn end_run_grant(&self, run_id: &str) -> bool {
        grants::end(&self.run_grants, run_id)
    }

    pub(super) fn run_grant(&self, run_id: &str) -> Option<grants::RunGrant> {
        self.run_grants
            .lock()
            .ok()
            .and_then(|map| map.get(run_id).cloned())
    }

    pub fn withdraw_run(&self, run_id: &str, reason: &str) -> Result<(), String> {
        grants::clear_run(&self.run_grants, run_id);
        self.private.withdraw_run(run_id, reason)?;
        self.queue.withdraw_run(run_id, reason)
    }

    pub fn withdraw_all(&self, reason: &str) -> Result<(), String> {
        grants::end_all(&self.run_grants);
        self.private.withdraw_all(reason);
        self.queue.withdraw_all(reason)
    }

    fn reconcile(&self, now: &str) -> Result<(), String> {
        for approval in self.queue.reconcile_candidates(now)? {
            match approval.state {
                ApprovalState::Pending => self.reconcile_pending(&approval, now)?,
                ApprovalState::Expired => self.reconcile_expired(&approval)?,
                ApprovalState::Withdrawn => crate::proposals::records::dispose_for_approval(
                    &self.store,
                    &approval,
                    "withdrawn",
                    "withdrawn before a decision",
                )?,
                _ => {}
            }
        }
        let ended: Vec<String> = self
            .run_grants
            .lock()
            .map(|map| {
                map.keys()
                    .filter(|run_id| self.store.run_terminal(run_id) != Some(false))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !ended.is_empty() {
            grants::clear_terminal(&self.run_grants, &ended);
        }
        Ok(())
    }

    fn reconcile_pending(&self, approval: &Approval, now: &str) -> Result<(), String> {
        if approval.outlives_run() {
            if is_expired(&approval.expires_at, now) {
                self.reconcile_expired(approval)?;
            }
            return Ok(());
        }
        match self.store.run_terminal(&approval.run_id) {
            None => self.queue.record_state(
                approval,
                "withdrawn",
                "run missing from the transcript store",
            ),
            Some(true) => {
                self.queue
                    .record_state(approval, "withdrawn", "run ended before a decision")
            }
            Some(false) if is_expired(&approval.expires_at, now) => {
                self.queue
                    .record_state(approval, "expired", "approval timeout; fail closed")
            }
            Some(false) => Ok(()),
        }
    }

    fn reconcile_expired(&self, approval: &Approval) -> Result<(), String> {
        self.queue
            .record_state(approval, "expired", "approval timeout; fail closed")?;
        crate::proposals::records::dispose_for_approval(
            &self.store,
            approval,
            "expired",
            "approval timeout; fail closed",
        )
    }

    pub(super) fn next_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}-{}",
            unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        )
    }
}
