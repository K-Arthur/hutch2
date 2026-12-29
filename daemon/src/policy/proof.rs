//! The park hook (push delivery on a non-private park) and the push proof
//! approval trigger. Private approvals live in `PrivateRuns` and never reach
//! this path; the hook also refuses any approval that names a private run.

use std::sync::Arc;

use hutch_policy::Money;

use super::PolicyGate;
use super::queue::{Approval, ParkRequest};

pub type ParkHook = Arc<dyn Fn(&Approval) + Send + Sync>;

impl PolicyGate {
    pub fn set_park_hook(&self, hook: Option<ParkHook>) {
        if let Ok(mut guard) = self.park_hook.lock() {
            *guard = hook;
        }
    }

    /// Mint a pending approval with no backend run for the S3.1 proof loop.
    /// It carries the same lifecycle, TTL and expiry rules as any other
    /// approval; it only skips the run binding because proof runs have none.
    pub fn park_proof_approval(&self, summary: &str) -> Result<Approval, String> {
        let now = crate::time::now_rfc3339();
        let files = self.files();
        let expires_at =
            crate::time::add_seconds(&now, u64::from(files.config.park_ttl_seconds))
                .ok_or_else(|| "the proof approval expiry could not be computed".to_string())?;
        let park = ParkRequest {
            approval_id: self.next_id("hutch-approval"),
            run_id: "push-proof".to_string(),
            session_id: None,
            action_class: "other".to_string(),
            action_tool: "push.proof".to_string(),
            target_kind: "other".to_string(),
            target_value: "push-proof".to_string(),
            kind: None,
            computer: None,
            command: None,
            summary: summary.to_string(),
            summary_truncated: false,
            cost_so_far: Money::unknown(),
            source_approval_id: "push-proof".to_string(),
            correlated_tool_call_id: None,
            options: vec!["approve_once".to_string(), "deny".to_string()],
            requested_at: now.clone(),
            expires_at,
            decision_id: self.next_id("policy-decision"),
            policy_reason: "push_proof".to_string(),
        };
        self.enqueue_and_notify(park)
    }

    pub(super) fn enqueue_and_notify(&self, park: ParkRequest) -> Result<Approval, String> {
        let approval = self.queue.enqueue(park)?;
        if self.private.is_private(&approval.run_id) || self.private.has_approval(&approval.id) {
            return Ok(approval);
        }
        let hook = self
            .park_hook
            .lock()
            .map_err(|_| "the park hook is unavailable".to_string())?
            .clone();
        if let Some(hook) = hook {
            hook(&approval);
        }
        Ok(approval)
    }
}
