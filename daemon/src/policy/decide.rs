use hutch_policy::{ActionClass, class_can_have_standing_rule};

use crate::json::Json;
use crate::proposals::records as proposal_records;

use super::{
    Approval, ApprovalState, GateError, PolicyGate, RuleError, RulePatch, RuleSpec, RuleView,
};

impl PolicyGate {
    pub fn decide(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, String> {
        self.decide_with_rule(approval_id, decision, decided_by, None)
            .map_err(|error| error.message)
    }

    pub fn decide_with_rule(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
        rule: Option<RuleSpec>,
    ) -> Result<Approval, GateError> {
        let _guard = self
            .decision
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        validate_origin(decided_by)?;
        if let Some(reason) = crate::policy::carve_out::private_approval_refusal(
            approval_id,
            decision,
            rule.is_some(),
        ) {
            return Err(GateError::new(
                "private_approval_class_not_supported",
                reason,
            ));
        }
        validate_rule_for_decision(decision, rule.as_ref())?;
        self.reconcile(&crate::time::now_rfc3339())
            .map_err(|message| GateError::new("approval_decision_failed", message))?;
        if let Some(result) = self.decide_private(approval_id, decision, decided_by, rule.is_some())
        {
            return result;
        }
        self.route_decision(approval_id, decision, decided_by, rule)
    }

    fn route_decision(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
        rule: Option<RuleSpec>,
    ) -> Result<Approval, GateError> {
        if let Some(approval) = self
            .queue
            .get(approval_id)
            .map_err(|message| GateError::new("approval_decision_failed", message))?
        {
            if approval.is_proposal() {
                return self.decide_proposal(approval, decision, decided_by, rule.is_some());
            }
            if approval.is_proof() && decision == "approve_class" {
                return Err(GateError::new(
                    "proof_requires_once",
                    "a push proof approval is approved once or denied; it cannot create a standing rule",
                ));
            }
        }
        if decision != "approve_class" {
            if decision == "allow_run" {
                return self.decide_allow_run(approval_id, decided_by, rule.is_some());
            }
            return self.decide_plain(approval_id, decision, decided_by);
        }
        self.decide_class(approval_id, decided_by, rule)
    }

    fn decide_class(
        &self,
        approval_id: &str,
        decided_by: &str,
        rule: Option<RuleSpec>,
    ) -> Result<Approval, GateError> {
        let approval = self.pending_approval(approval_id)?;
        if approval.state != ApprovalState::Pending {
            return Err(GateError::new(
                "approval_decision_failed",
                match approval.state {
                    ApprovalState::Expired => {
                        format!("approval {} expired; it fails closed", approval.id)
                    }
                    other => format!("approval {} is already {}", approval.id, other.as_str()),
                },
            ));
        }
        self.check_rule_class(&approval)?;
        let spec = self.spec_for(&approval, rule)?;
        let created = self
            .rules
            .create(&spec, decided_by, Some(&approval.run_id))
            .map_err(GateError::from)?;
        let decided = match self.queue.decide_with_rule(
            approval_id,
            "approve_class",
            decided_by,
            Some(&created.id),
        ) {
            Ok(decided) => decided,
            Err(message) => {
                if let Err(error) = self.rules.revoke(&created.id, decided_by) {
                    eprintln!(
                        "hutch policy: cannot revoke orphaned standing rule: {}",
                        error.message
                    );
                }
                return Err(GateError::new("approval_decision_failed", message));
            }
        };
        self.record_override(&decided, "approve_class", decided_by)?;
        Ok(decided)
    }

    fn decide_plain(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, GateError> {
        let approval = self
            .queue
            .decide(approval_id, decision, decided_by)
            .map_err(|message| GateError::new("approval_decision_failed", message))?;
        self.record_override(&approval, decision, decided_by)?;
        Ok(approval)
    }

    fn grant_target(&self, approval: &Approval) -> Result<(String, String), GateError> {
        let host = crate::computer::page::web_url(&approval.target_value)
            .map_err(|reason| {
                GateError::new(
                    "invalid_approval",
                    format!("this approval has no site address to grant: {reason}"),
                )
            })?
            .host;
        let bot_id = self
            .store
            .run(&approval.run_id)
            .map_err(|error| GateError::new("approval_decision_failed", error.to_string()))?
            .map(|detail| detail.run.bot_id)
            .ok_or_else(|| {
                GateError::new(
                    "approval_decision_failed",
                    "the run for this computer approval is missing",
                )
            })?;
        Ok((host, bot_id))
    }

    /// `allow_run` allows one computer site for the rest of one run. It is
    /// offered only on a computer approval and never creates a standing rule.
    fn decide_allow_run(
        &self,
        approval_id: &str,
        decided_by: &str,
        rule_present: bool,
    ) -> Result<Approval, GateError> {
        if rule_present {
            return Err(GateError::new(
                "invalid_standing_rule",
                "allow_run is a run grant; it does not take a standing rule",
            ));
        }
        let approval = self.pending_approval(approval_id)?;
        if approval.kind.as_deref() != Some("computer")
            || !approval.options.iter().any(|option| option == "allow_run")
        {
            return Err(GateError::new(
                "invalid_decision",
                "allow_run is not offered for this approval",
            ));
        }
        if approval.state != ApprovalState::Pending {
            return self
                .queue
                .decide_with_rule(&approval.id, "allow_run", decided_by, None)
                .map_err(|message| GateError::new("approval_decision_failed", message));
        }
        let (host, bot_id) = self.grant_target(&approval)?;
        let decided = self
            .queue
            .decide_with_rule(&approval.id, "allow_run", decided_by, None)
            .map_err(|message| GateError::new("approval_decision_failed", message))?;
        self.record_override(&decided, "allow_run", decided_by)?;
        let grant =
            super::grants::new_grant(&approval.run_id, &bot_id, &approval.action_class, &host);
        let mut grants = self
            .run_grants
            .lock()
            .map_err(|_| GateError::new("approval_decision_failed", "grant map unavailable"))?;
        grants.insert(approval.run_id.clone(), grant);
        Ok(decided)
    }

    fn decide_proposal(
        &self,
        approval: Approval,
        decision: &str,
        decided_by: &str,
        rule_present: bool,
    ) -> Result<Approval, GateError> {
        if decision == "approve_class" || rule_present {
            return Err(GateError::new(
                "proposal_requires_once",
                "a proposal is approved once or denied; it cannot create a standing rule",
            ));
        }
        if !matches!(decision, "approve_once" | "deny") {
            return Err(GateError::new(
                "approval_decision_failed",
                format!("unknown approval decision {decision}"),
            ));
        }
        if approval.state == ApprovalState::Expired {
            let _ = self
                .queue
                .record_state(&approval, "expired", "approval timeout; fail closed");
            self.dispose_proposal(&approval, "expired", "approval timeout; fail closed")?;
            return Err(GateError::new(
                "approval_decision_failed",
                format!("approval {} expired; it fails closed", approval.id),
            ));
        }
        if approval.state != ApprovalState::Pending {
            return self
                .queue
                .decide(&approval.id, decision, decided_by)
                .map_err(|message| GateError::new("approval_decision_failed", message));
        }
        let proposed = proposal_records::find_proposed(&self.store, &approval.source_approval_id)
            .map_err(|message| GateError::new("approval_decision_failed", message))?
            .ok_or_else(|| GateError::new("unknown_proposal", "proposal record is missing"))?;
        if decision == "approve_once" {
            crate::proposals::apply::verify_ready(&self.app_data, &proposed)
                .map_err(|error| GateError::new(error.code, error.message))?;
        }
        let decided = self
            .queue
            .decide(&approval.id, decision, decided_by)
            .map_err(|message| GateError::new("approval_decision_failed", message))?;
        self.record_override(&decided, decision, decided_by)?;
        self.settle_proposal(&decided, decision, &proposed)?;
        Ok(decided)
    }

    fn settle_proposal(
        &self,
        approval: &Approval,
        decision: &str,
        proposed: &Json,
    ) -> Result<(), GateError> {
        if decision == "deny" {
            return self.dispose_proposal(approval, "denied", "the user denied the proposal");
        }
        match crate::proposals::apply::apply(&self.app_data, &self.store, approval, proposed) {
            Ok(detail) => self.dispose_proposal(approval, "applied", &detail),
            Err(error) => {
                let _ = self.dispose_proposal(approval, "apply_failed", &error.message);
                Err(GateError::new("proposal_apply_failed", error.message))
            }
        }
    }

    fn dispose_proposal(
        &self,
        approval: &Approval,
        disposition: &str,
        detail: &str,
    ) -> Result<(), GateError> {
        proposal_records::dispose_for_approval(&self.store, approval, disposition, detail)
            .map_err(|message| GateError::new("approval_decision_failed", message))
    }

    fn record_override(
        &self,
        approval: &Approval,
        decision: &str,
        decided_by: &str,
    ) -> Result<(), GateError> {
        super::intent::record_override(&self.store, approval, decision, decided_by)
            .map_err(|message| GateError::new("approval_decision_failed", message))
    }

    fn pending_approval(&self, approval_id: &str) -> Result<Approval, GateError> {
        self.queue
            .get(approval_id)
            .map_err(|message| GateError::new("approval_decision_failed", message))?
            .ok_or_else(|| {
                GateError::new(
                    "unknown_approval",
                    format!("unknown approval {approval_id}"),
                )
            })
    }

    fn check_rule_class(&self, approval: &Approval) -> Result<(), GateError> {
        let class = ActionClass::parse(&approval.action_class).ok_or_else(|| {
            GateError::new(
                "invalid_standing_rule",
                format!("unknown action class {}", approval.action_class),
            )
        })?;
        if !class_can_have_standing_rule(class) {
            let error = GateError::new(
                "denied_barred_class",
                format!("{class} is a barred action class; no standing rule may authorise it"),
            );
            self.refuse_rule(approval, &error);
            return Err(error);
        }
        if class == ActionClass::Send {
            let error = GateError::new(
                "denied_send_not_reply",
                "no standing rule may authorise a new send; the thread exception is created through the standing-rule surface and authorises nothing until the intent checker lands",
            );
            self.refuse_rule(approval, &error);
            return Err(error);
        }
        Ok(())
    }

    fn spec_for(&self, approval: &Approval, rule: Option<RuleSpec>) -> Result<RuleSpec, GateError> {
        let mut spec = match rule {
            Some(spec) => spec,
            None => default_rule(approval)?,
        };
        if spec.action_class.is_empty() {
            spec.action_class = approval.action_class.clone();
        }
        if spec.action_class != approval.action_class {
            let error = GateError::new(
                "invalid_standing_rule",
                "the rule's action class must match the approved action",
            );
            self.refuse_rule(approval, &error);
            return Err(error);
        }
        Ok(spec)
    }

    fn refuse_rule(&self, approval: &Approval, error: &GateError) {
        let spec = attempted_rule(approval);
        let rule_error = RuleError {
            code: error.code,
            message: error.message.clone(),
        };
        if let Err(message) = self.rules.refuse(&spec, &rule_error) {
            eprintln!("hutch policy: cannot record rule refusal: {message}");
        }
    }

    pub fn create_rule(&self, spec: &RuleSpec, created_by: &str) -> Result<RuleView, RuleError> {
        self.rules.create(spec, created_by, None)
    }

    pub fn edit_rule(
        &self,
        id: &str,
        patch: &RulePatch,
        edited_by: &str,
    ) -> Result<RuleView, RuleError> {
        self.rules.edit(id, patch, edited_by)
    }

    pub fn revoke_rule(&self, id: &str, revoked_by: &str) -> Result<RuleView, RuleError> {
        self.rules.revoke(id, revoked_by)
    }

    pub fn list_rules(&self) -> Vec<RuleView> {
        self.rules.list()
    }
}

fn validate_origin(decided_by: &str) -> Result<(), GateError> {
    if decided_by.trim().is_empty() {
        return Err(GateError::new(
            "invalid_decision_origin",
            "an approval decision needs an origin",
        ));
    }
    Ok(())
}

fn validate_rule_for_decision(decision: &str, rule: Option<&RuleSpec>) -> Result<(), GateError> {
    if rule.is_some() && decision != "approve_class" {
        return Err(GateError::new(
            "invalid_standing_rule",
            "a standing rule can only accompany approve_class",
        ));
    }
    Ok(())
}

fn default_rule(approval: &Approval) -> Result<RuleSpec, GateError> {
    let now = crate::time::now_rfc3339();
    let expires_at = crate::time::add_seconds(&now, 7 * 24 * 3_600).ok_or_else(|| {
        GateError::new(
            "invalid_standing_rule",
            "the rule expiry could not be computed",
        )
    })?;
    Ok(RuleSpec {
        action_class: approval.action_class.clone(),
        scope_kind: "action_class".to_string(),
        scope_value: approval.action_class.clone(),
        expires_at,
        max_uses: 100,
        send_exception: None,
    })
}

fn attempted_rule(approval: &Approval) -> RuleSpec {
    RuleSpec {
        action_class: approval.action_class.clone(),
        scope_kind: "action_class".to_string(),
        scope_value: approval.action_class.clone(),
        expires_at: crate::time::now_rfc3339(),
        max_uses: 1,
        send_exception: None,
    }
}
