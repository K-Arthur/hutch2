use std::collections::HashSet;

use crate::app::{App, Focus, Overlay, Screen};
use crate::model::{Problem, RunDetail};
use crate::work::approval::ApprovalView;
use crate::work::rules::StandingRule;
use crate::work::time::{is_expired, now_secs};

impl App {
    pub(crate) fn apply_approvals(&mut self, result: Result<Vec<ApprovalView>, Problem>) {
        match result {
            Ok(list) => {
                let now = now_secs();
                let old_pending: HashSet<String> = self
                    .work
                    .approvals
                    .iter()
                    .filter(|approval| approval.is_decidable(now))
                    .map(|approval| approval.id.clone())
                    .collect();
                let newly_pending: Vec<String> = list
                    .iter()
                    .filter(|approval| {
                        approval.is_decidable(now) && !old_pending.contains(&approval.id)
                    })
                    .map(|approval| approval.id.clone())
                    .collect();
                self.work.approvals = list;
                self.work.approvals_loaded = true;
                self.work.approvals_error = None;
                self.work.refresh_batch_setting(&self.app_data);
                let pending: HashSet<String> = self
                    .work
                    .approvals
                    .iter()
                    .filter(|approval| approval.is_decidable(now))
                    .map(|approval| approval.id.clone())
                    .collect();
                for id in &newly_pending {
                    self.record_approval_attention(id);
                }
                self.work.refusals.retain(|id, _| pending.contains(id));
                self.work.inflight.retain(|id, _| pending.contains(id));
                self.approval_attention.retain(|id, _| pending.contains(id));
                self.clamp_batch_selected();
                self.focus_new_pending(&newly_pending);
                self.focus_new_private_pending(&newly_pending);
            }
            Err(problem) => self.work.approvals_error = Some(problem.text()),
        }
    }

    fn focus_new_pending(&mut self, newly_pending: &[String]) {
        if !matches!(self.screen, Screen::Chat)
            || self.overlay != Overlay::None
            || self.focus != Focus::Composer
        {
            return;
        }
        let Some(run_id) = self.current_run_id() else {
            return;
        };
        let target = newly_pending.iter().rev().find(|id| {
            self.work
                .approvals
                .iter()
                .any(|approval| &approval.id == *id && approval.run_id == run_id)
        });
        if let Some(id) = target {
            if !self.focus_approval_item(id) {
                self.work.pending_focus_approval = Some(id.clone());
            } else {
                self.set_notice("approval parked · waiting on you");
            }
        }
    }

    fn focus_new_private_pending(&mut self, newly_pending: &[String]) {
        if self.screen != crate::app::Screen::PrivateChat
            || self.overlay != Overlay::None
            || self.focus != Focus::Composer
        {
            return;
        }
        let Some(run_id) = self.private.run_id().map(str::to_string) else {
            return;
        };
        let target = newly_pending.iter().rev().find(|id| {
            self.work.approvals.iter().any(|approval| {
                &approval.id == *id && approval.run_id == run_id && approval.state == "pending"
            })
        });
        if let Some(id) = target
            && self.focus_private_approval(id)
        {
            self.set_notice("approval parked · waiting on you · content drops when the run ends");
        }
    }

    pub(crate) fn apply_pending_focus(&mut self) {
        if self.screen != Screen::Chat || self.focus != Focus::Composer {
            return;
        }
        let Some(id) = self.work.pending_focus_approval.clone() else {
            return;
        };
        if self.focus_approval_item(&id) {
            self.work.pending_focus_approval = None;
            self.set_notice("approval parked · waiting on you");
        }
    }

    pub(crate) fn apply_approval_decided(
        &mut self,
        approval_id: String,
        decision: String,
        key: String,
        result: Result<ApprovalView, Problem>,
    ) {
        let _ = key;
        self.work.inflight.remove(&approval_id);
        match result {
            Ok(view) => {
                self.work.refusals.remove(&approval_id);
                if let Some(existing) = self
                    .work
                    .approvals
                    .iter_mut()
                    .find(|approval| approval.id == approval_id)
                {
                    *existing = view;
                }
                self.set_notice(format!(
                    "decision recorded: {decision} · outcome is read from the store"
                ));
            }
            Err(problem) => {
                if matches!(
                    problem.code.as_str(),
                    "denied_barred_class"
                        | "denied_send_not_reply"
                        | "private_approval_class_not_supported"
                ) {
                    self.work.refusals.insert(
                        approval_id.clone(),
                        format!("{}: {}", problem.code, problem.message),
                    );
                    self.set_notice(format!(
                        "approve class refused: {} · approval stays pending",
                        problem.code
                    ));
                } else {
                    self.set_notice(format!("decision failed: {}", problem.text()));
                }
            }
        }
        self.dispatch_refresh_work();
        self.dirty = true;
    }

    pub(crate) fn apply_rules(&mut self, result: Result<Vec<StandingRule>, Problem>) {
        match result {
            Ok(list) => {
                self.work.rules = list;
                self.work.rules_loaded = true;
                self.work.rules_error = None;
                self.work.refresh_batch_setting(&self.app_data);
                if self.work.rules.is_empty() {
                    self.work.rule_selected = 0;
                    if self.focus == Focus::RulesList {
                        self.focus = Focus::ActivityStream;
                    }
                } else {
                    self.work.rule_selected =
                        self.work.rule_selected.min(self.work.rules.len() - 1);
                }
                if let Some(id) = &self.work.rule_confirm
                    && !self.work.rules.iter().any(|rule| &rule.id == id)
                {
                    self.work.rule_confirm = None;
                }
                self.clamp_batch_selected();
            }
            Err(problem) => {
                self.work.rules_loaded = false;
                self.work.rules_error = Some(problem.text());
            }
        }
    }

    pub(crate) fn apply_rule_changed(
        &mut self,
        rule_id: String,
        result: Result<StandingRule, Problem>,
    ) {
        match result {
            Ok(view) => {
                if let Some(existing) = self.work.rules.iter_mut().find(|rule| rule.id == rule_id) {
                    *existing = view.clone();
                } else {
                    self.work.rules.push(view.clone());
                    self.work
                        .rules
                        .sort_by(|left, right| left.id.cmp(&right.id));
                }
                self.work.rule_confirm = None;
                self.set_notice(format!("standing rule {rule_id}: {}", view.state_word()));
            }
            Err(problem) => self.set_notice(format!("rule update failed: {}", problem.text())),
        }
        self.dirty = true;
    }

    pub(crate) fn apply_caps_updated(&mut self, result: Result<crate::model::CapsView, Problem>) {
        match result {
            Ok(caps) => {
                self.caps = Some(caps);
                self.set_notice("policy caps saved");
                self.refresh_spend_snapshot();
            }
            Err(problem) => self.set_notice(format!("caps update failed: {}", problem.text())),
        }
        self.dirty = true;
    }

    pub(crate) fn apply_run_detail_event(
        &mut self,
        run_id: String,
        result: Result<RunDetail, Problem>,
    ) {
        match result {
            Ok(detail) => {
                self.store_detail_snapshot(detail);
                self.apply_pending_focus();
                self.refresh_spend_snapshot();
                self.clamp_run_selection();
            }
            Err(problem) => {
                let text = problem.text();
                self.work.details.remove(&run_id);
                self.work.detail_errors.insert(run_id.clone(), text.clone());
                self.refresh_spend_snapshot();
                if self.screen == Screen::RunDetail
                    && self.work.run_detail_run.as_deref() == Some(run_id.as_str())
                {
                    self.set_notice(format!("run detail unavailable: {text}"));
                }
            }
        }
        self.dirty = true;
    }

    pub(crate) fn apply_details(&mut self, results: Vec<(String, Result<RunDetail, Problem>)>) {
        for (run_id, result) in results {
            if self.private.run_id() == Some(run_id.as_str()) {
                self.apply_private_detail(run_id, result);
                continue;
            }
            match result {
                Ok(detail) => self.store_detail_snapshot(detail),
                Err(problem) => {
                    self.work.details.remove(&run_id);
                    self.work.detail_errors.insert(run_id, problem.text());
                }
            }
        }
        self.work.refresh_batch_setting(&self.app_data);
        self.clamp_batch_selected();
        self.clamp_run_selection();
        self.apply_pending_focus();
        self.refresh_spend_snapshot();
        if self.screen == Screen::Search {
            self.refresh_search();
        }
        self.dirty = true;
    }

    fn store_detail_snapshot(&mut self, detail: RunDetail) {
        let run_id = detail.run.id.clone();
        if self.private.run_id() == Some(run_id.as_str()) {
            self.apply_private_detail(run_id, Ok(detail));
            return;
        }
        self.work.details.insert(run_id.clone(), detail.clone());
        self.work.detail_errors.remove(&run_id);
        if self
            .current_run
            .as_ref()
            .is_some_and(|current| current.id == run_id)
        {
            self.merge_current_detail(detail);
        }
    }

    fn clamp_batch_selected(&mut self) {
        let count = self
            .current_run_id()
            .map(|run_id| self.batched_ids(&run_id).len())
            .unwrap_or(0);
        if count == 0 {
            self.work.batch_selected = 0;
        } else {
            self.work.batch_selected = self.work.batch_selected.min(count - 1);
        }
    }

    fn clamp_run_selection(&mut self) {
        let Some(run_id) = self.work.run_detail_run.clone() else {
            return;
        };
        let Some(view) = self.run_detail_view(&run_id) else {
            return;
        };
        if view.steps.is_empty() {
            self.work.step_selected = 0;
        } else {
            self.work.step_selected = self.work.step_selected.min(view.steps.len() - 1);
        }
        if view.receipts.is_empty() {
            self.work.receipt_selected = 0;
        } else {
            self.work.receipt_selected = self.work.receipt_selected.min(view.receipts.len() - 1);
        }
    }

    pub fn refresh_spend_snapshot(&mut self) {
        let summary = self.spend_summary_from_store();
        self.spend = Some(summary);
        self.spend_error = None;
    }

    pub fn merge_current_detail(&mut self, detail: RunDetail) {
        let mut merged = self.records.clone();
        for record in detail.events.iter().chain(detail.unmapped.iter()) {
            let Some(seq) = record.get("run_seq").and_then(|value| value.as_u64()) else {
                continue;
            };
            if let Some(existing) = merged
                .iter_mut()
                .find(|item| item.get("run_seq").and_then(|value| value.as_u64()) == Some(seq))
            {
                *existing = record.clone();
            } else {
                merged.push(record.clone());
            }
        }
        merged.sort_by_key(|record| {
            record
                .get("run_seq")
                .and_then(|value| value.as_u64())
                .unwrap_or(0)
        });
        self.current_run = Some(detail.run.clone());
        self.chat_prompt = detail.run.prompt.clone();
        self.records = merged;
        self.tool_calls = detail.tool_calls.clone();
        self.detail = Some(detail);
    }

    pub fn approval_still_pending(&self, approval_id: &str) -> bool {
        self.work
            .approvals
            .iter()
            .any(|approval| approval.id == approval_id && approval.is_decidable(now_secs()))
    }

    pub fn approval_expired_local(&self, approval_id: &str) -> bool {
        self.work
            .approvals
            .iter()
            .find(|approval| approval.id == approval_id)
            .is_some_and(|approval| is_expired(&approval.expires_at, now_secs()))
    }
}
