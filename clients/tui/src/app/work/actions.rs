use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::api_work;
use crate::app::{App, Overlay};
use crate::events::WorkerCommand;
use crate::work::state::{CapsEdit, RuleEdit};
use crate::work::time::now_secs;

const RULE_SCOPE_KINDS: [&str; 5] = ["app", "path", "domain", "sender", "action_class"];

impl App {
    pub fn dispatch_decide_approval(&mut self, approval_id: &str, decision: &str) {
        let Some(approval) = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.id == approval_id)
            .cloned()
        else {
            self.set_notice("approval is not in the channel snapshot");
            return;
        };
        if !approval.is_decidable(now_secs()) {
            self.set_notice(format!(
                "approval is {}; it cannot be decided",
                approval.state_word(now_secs())
            ));
            return;
        }
        if decision == "approve_class" && !approval.approve_class_offered() {
            self.set_notice(format!(
                "approve class is not offered for {}; approve once or deny",
                approval.action.class
            ));
            return;
        }
        if decision == "allow_run" && !approval.allow_run_offered() {
            self.set_notice("allow on this site is not offered for this approval");
            return;
        }
        if !approval.options.is_empty() && !approval.has_option(decision) {
            self.set_notice(format!("{decision} is not offered by this approval"));
            return;
        }
        if let Some(inflight) = self.work.inflight.get(approval_id) {
            self.set_notice(format!("a {inflight} decision is already in flight"));
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let key = api_work::decision_key(approval_id, decision);
        self.work
            .inflight
            .insert(approval_id.to_string(), decision.to_string());
        let _ = tx.send(WorkerCommand::DecideApproval {
            approval,
            decision: decision.to_string(),
            key,
        });
        if decision != "approve_class" {
            self.work.refusals.remove(approval_id);
        }
        self.set_notice(format!(
            "decision sent: {decision} · outcome is read from the store"
        ));
    }

    pub fn dispatch_open_approval_picture(&mut self, approval_id: &str) {
        let Some(approval) = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.id == approval_id)
        else {
            self.set_notice("approval is not in the channel snapshot");
            return;
        };
        if !approval.is_computer() || !approval.screenshot_available() {
            self.set_notice("this approval has no picture; showing its record instead");
            self.open_approval_record(approval_id);
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::OpenApprovalPicture {
            approval_id: approval_id.to_string(),
        });
        self.set_notice("reading the redacted picture for your image viewer");
        self.dirty = true;
    }

    pub fn dispatch_batch_approve(&mut self) {
        let Some(run_id) = self.current_run_id() else {
            self.set_notice("no run to batch");
            return;
        };
        let ids = self.batched_ids(&run_id);
        let mut sent = 0usize;
        for id in ids {
            let decidable = self
                .work
                .approvals
                .iter()
                .find(|approval| approval.id == id)
                .is_some_and(|approval| approval.is_decidable(now_secs()));
            if decidable && !self.work.inflight.contains_key(&id) {
                self.dispatch_decide_approval(&id, "approve_once");
                sent += 1;
            }
        }
        if sent == 0 {
            self.set_notice("no pending decidable items in this batch");
        } else {
            self.set_notice(format!(
                "batch: {sent} approve-once decisions sent item by item"
            ));
        }
    }

    pub fn dispatch_refresh_work(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshWork);
        }
    }

    pub fn dispatch_refresh_spend(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshSpend);
        }
    }

    pub fn dispatch_revoke_selected_rule(&mut self) {
        let Some(rule) = self.selected_rule().cloned() else {
            self.set_notice("no standing rule selected");
            return;
        };
        if rule.state == "revoked" || rule.revoked_at.is_some() {
            self.set_notice("rule is already revoked");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let key = api_work::change_key("revoke", &rule.id);
        let _ = tx.send(WorkerCommand::RevokeRule {
            rule_id: rule.id.clone(),
            key,
        });
        self.work.rule_confirm = None;
        self.set_notice(format!("revoking standing rule {}", rule.id));
    }

    pub fn submit_rule_edit(&mut self, edit: RuleEdit) {
        let max_uses = match edit.max_uses.trim().parse::<u32>() {
            Ok(value) if (1..=1000).contains(&value) => value,
            _ => {
                self.rule_edit_error(edit, "max_uses must be a number from 1 to 1000");
                return;
            }
        };
        if crate::work::parse_rfc3339_secs(edit.expires_at.trim()).is_none() {
            self.rule_edit_error(edit, "expires_at must be an RFC 3339 timestamp");
            return;
        }
        if edit.scope_value.trim().is_empty() {
            self.rule_edit_error(edit, "scope value must not be empty");
            return;
        }
        if !RULE_SCOPE_KINDS.contains(&edit.scope_kind.as_str()) {
            self.rule_edit_error(edit, "unknown scope kind");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let patch = json!({
            "scope_kind": edit.scope_kind,
            "scope_value": edit.scope_value.trim(),
            "expires_at": edit.expires_at.trim(),
            "max_uses": max_uses,
        });
        let key = api_work::change_key("edit-rule", &edit.rule_id);
        let _ = tx.send(WorkerCommand::EditRule {
            rule_id: edit.rule_id.clone(),
            patch,
            key,
        });
        self.overlay = Overlay::None;
        self.set_notice(format!("saving standing rule {}", edit.rule_id));
    }

    fn rule_edit_error(&mut self, mut edit: RuleEdit, message: &str) {
        edit.error = Some(message.to_string());
        self.overlay = Overlay::RuleEdit(edit);
        self.dirty = true;
    }

    pub fn submit_caps_edit(&mut self, form: CapsEdit, scroll: usize) {
        let per_run = match parse_bound(&form.per_run) {
            Ok(value) => value,
            Err(message) => {
                self.caps_edit_error(form, scroll, &message);
                return;
            }
        };
        let per_day = match parse_bound(&form.per_day) {
            Ok(value) => value,
            Err(message) => {
                self.caps_edit_error(form, scroll, &message);
                return;
            }
        };
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let mut classes = BTreeMap::new();
        if let Some(caps) = &self.caps {
            for (class, amount) in &caps.caps.per_action_class_usd {
                classes.insert(class.clone(), Value::from(*amount));
            }
        }
        let body = json!({
            "per_run_usd": per_run,
            "per_day_usd": per_day,
            "per_action_class_usd": classes,
        });
        let key = api_work::change_key("caps", "policy");
        let _ = tx.send(WorkerCommand::UpdateCaps { caps: body, key });
        self.overlay = Overlay::Spend { scroll, form: None };
        self.set_notice("saving policy caps");
    }

    fn caps_edit_error(&mut self, mut form: CapsEdit, scroll: usize, message: &str) {
        form.error = Some(message.to_string());
        self.overlay = Overlay::Spend {
            scroll,
            form: Some(form),
        };
        self.dirty = true;
    }

    pub fn cycle_scope_kind(&mut self, edit: &mut RuleEdit, step: isize) {
        let current = RULE_SCOPE_KINDS
            .iter()
            .position(|kind| *kind == edit.scope_kind)
            .unwrap_or(0) as isize;
        let len = RULE_SCOPE_KINDS.len() as isize;
        let next = (current + step).rem_euclid(len) as usize;
        edit.scope_kind = RULE_SCOPE_KINDS[next].to_string();
    }
}

fn parse_bound(text: &str) -> Result<Option<f64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| format!("{trimmed} is not a number"))?;
    if !value.is_finite() || value < 0.0 {
        return Err("caps must be finite and zero or greater".to_string());
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_parsing_keeps_empty_null_and_rejects_negative() {
        assert_eq!(parse_bound(""), Ok(None));
        assert_eq!(parse_bound(" 0.5 "), Ok(Some(0.5)));
        assert!(parse_bound("-1").is_err());
        assert!(parse_bound("abc").is_err());
    }
}
