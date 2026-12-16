use std::collections::HashSet;

use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::transcript::{Item, ItemKind};
use crate::work::activity::{ActivityEntry, activity_entries};
use crate::work::approval::ApprovalView;
use crate::work::diff::{DiffView, build_diff};
use crate::work::inbox::{ApprovalCard, build_card};
use crate::work::regret::{Regret, compute_regret};
use crate::work::rules::StandingRule;
use crate::work::run::{RunDetailView, build_run_detail};
use crate::work::spend::SpendView;
use crate::work::state::{CapsEdit, RuleEdit};
use crate::work::time::now_secs;

mod actions;
mod events;

impl App {
    pub fn set_app_data(&mut self, app_data: std::path::PathBuf) {
        self.app_data = app_data;
        self.load_theme_preference();
        self.load_performance_mode_preference();
        self.work.refresh_batch_setting(&self.app_data);
        self.refresh_spend_store_records();
    }

    pub fn refresh_batch_setting(&mut self) {
        self.work.refresh_batch_setting(&self.app_data);
    }

    pub fn card_for(&self, approval: &ApprovalView) -> ApprovalCard {
        let detail = self.work.details.get(&approval.run_id);
        let refusal = self.work.refusals.get(&approval.id).cloned();
        build_card(approval, detail, self.work.batch_setting, refusal)
    }

    pub fn card_by_id(&self, approval_id: &str) -> Option<ApprovalCard> {
        self.work
            .approvals
            .iter()
            .find(|approval| approval.id == approval_id)
            .map(|approval| self.card_for(approval))
    }

    pub fn current_run_id(&self) -> Option<String> {
        self.current_run
            .as_ref()
            .map(|run| run.id.clone())
            .or_else(|| self.runs.first().map(|run| run.id.clone()))
    }

    pub fn batched_ids(&self, run_id: &str) -> Vec<String> {
        self.work
            .approvals
            .iter()
            .filter(|approval| approval.run_id == run_id)
            .filter(|approval| self.card_for(approval).batching.batched)
            .map(|approval| approval.id.clone())
            .collect()
    }

    pub fn regret(&self) -> Regret {
        let rules = if self.work.rules_loaded {
            Some(self.work.rules.as_slice())
        } else {
            None
        };
        compute_regret(&self.work.approvals, rules, now_secs())
    }

    pub fn spend_view(&self) -> SpendView {
        self.spend_view_from_store()
    }

    pub fn activity(&self) -> Vec<ActivityEntry> {
        activity_entries(&self.work.details, &self.work.approvals, &self.work.rules)
    }

    pub fn run_detail_view(&self, run_id: &str) -> Option<RunDetailView> {
        self.work
            .details
            .get(run_id)
            .map(|detail| build_run_detail(detail, now_secs()))
    }

    pub fn diff_view(&self, run_id: &str) -> Option<DiffView> {
        self.work
            .details
            .get(run_id)
            .map(|detail| build_diff(detail, &self.work.approvals))
    }

    pub fn selected_run_id(&self) -> Option<String> {
        self.work
            .run_detail_run
            .clone()
            .or_else(|| self.current_run_id())
    }

    pub fn augment_timeline(&self, items: &mut Vec<Item>) {
        let Some(run_id) = self.current_run_id() else {
            return;
        };
        let batched = self.batched_ids(&run_id);
        items.retain(|item| match &item.kind {
            ItemKind::Approval(id) => !batched.contains(id),
            ItemKind::Batch(_) => false,
            _ => true,
        });
        let mut existing: HashSet<String> = items
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::Approval(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for approval in self
            .work
            .approvals
            .iter()
            .filter(|approval| approval.run_id == run_id)
        {
            if batched.contains(&approval.id) || !existing.insert(approval.id.clone()) {
                continue;
            }
            items.push(Item {
                kind: ItemKind::Approval(approval.id.clone()),
                time: Some(approval.requested_short()),
            });
        }
        if !batched.is_empty() {
            items.push(Item {
                kind: ItemKind::Batch(batched),
                time: None,
            });
        }
    }

    pub fn focus_approval_item(&mut self, approval_id: &str) -> bool {
        let items = self.timeline();
        let found = items.iter().position(|item| match &item.kind {
            ItemKind::Approval(id) => id == approval_id,
            ItemKind::Batch(ids) => ids.iter().any(|id| id == approval_id),
            _ => false,
        });
        if let Some(index) = found {
            self.focus = Focus::Stream;
            self.stream_focus = Some(index);
            true
        } else {
            false
        }
    }

    pub fn open_spend_overlay(&mut self) {
        self.overlay = Overlay::Spend {
            scroll: 0,
            form: None,
        };
        self.refresh_spend_store_records();
        self.refresh_spend_snapshot();
        self.dispatch_refresh_spend();
        self.dirty = true;
    }

    pub fn open_go_to(&mut self) {
        self.overlay = Overlay::GoTo { selected: 0 };
        self.dirty = true;
    }

    pub fn open_activity(&mut self) {
        if !matches!(
            self.screen,
            Screen::Activity | Screen::RunDetail | Screen::Coding
        ) {
            self.work.return_screen = self.screen;
        }
        self.screen = Screen::Activity;
        self.work.activity_focus = if self.work.rules.is_empty() {
            crate::work::ActivityPane::Stream
        } else {
            crate::work::ActivityPane::Rules
        };
        self.focus = match self.work.activity_focus {
            crate::work::ActivityPane::Stream => Focus::ActivityStream,
            crate::work::ActivityPane::Rules => Focus::RulesList,
        };
        self.work.activity_selected = 0;
        self.work.rule_selected = 0;
        self.work.rule_confirm = None;
        self.overlay = Overlay::None;
        self.dispatch_refresh_work();
        self.dirty = true;
    }

    pub fn open_run_detail(&mut self, run_id: &str) {
        self.work.run_return = Some(self.screen);
        self.work.run_detail_run = Some(run_id.to_string());
        self.work.step_selected = 0;
        self.work.receipt_selected = 0;
        self.work.run_focus = crate::work::RunPane::Steps;
        self.screen = Screen::RunDetail;
        self.focus = Focus::RunSteps;
        self.overlay = Overlay::None;
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchRunDetail {
                run_id: run_id.to_string(),
            });
            let _ = tx.send(WorkerCommand::RefreshWork);
        }
        self.dirty = true;
    }

    pub fn open_coding(&mut self, run_id: &str) {
        if !matches!(self.screen, Screen::RunDetail | Screen::Coding) {
            self.work.return_screen = self.screen;
        }
        self.work.diff_run = Some(run_id.to_string());
        self.work.diff_scroll = 0;
        self.screen = Screen::Coding;
        self.focus = Focus::Stream;
        self.stream_focus = None;
        self.overlay = Overlay::None;
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchRunDetail {
                run_id: run_id.to_string(),
            });
        }
        self.dirty = true;
    }

    pub fn return_from_sub_screen(&mut self) {
        let target = if self.screen == Screen::RunDetail {
            self.work
                .run_return
                .take()
                .unwrap_or(self.work.return_screen)
        } else {
            self.work.return_screen
        };
        self.screen = target;
        self.focus = Focus::Composer;
        self.overlay = Overlay::None;
        self.work.rule_confirm = None;
        self.dirty = true;
    }

    pub fn open_approval_record(&mut self, approval_id: &str) {
        self.overlay = Overlay::Record {
            approval_id: approval_id.to_string(),
            scroll: 0,
        };
        self.dirty = true;
    }

    pub fn open_rule_edit(&mut self) {
        let Some(rule) = self.selected_rule().cloned() else {
            self.set_notice("no standing rule selected");
            return;
        };
        self.overlay = Overlay::RuleEdit(RuleEdit {
            rule_id: rule.id,
            action_class: rule.action_class,
            scope_kind: rule.scope.kind,
            scope_value: rule.scope.value,
            expires_at: rule.expires_at,
            max_uses: rule.max_uses.to_string(),
            field: 0,
            error: None,
        });
        self.dirty = true;
    }

    pub fn selected_rule(&self) -> Option<&StandingRule> {
        if self.work.rules.is_empty() {
            return None;
        }
        let index = self.work.rule_selected.min(self.work.rules.len() - 1);
        self.work.rules.get(index)
    }

    pub fn open_caps_edit(&mut self, scroll: usize) {
        let Some(caps) = self.caps.as_ref() else {
            self.set_notice("caps have not been read from the channel yet");
            return;
        };
        if !caps.available {
            self.set_notice(format!(
                "caps unavailable: {}",
                caps.unavailable_reason
                    .as_deref()
                    .unwrap_or("the policy store could not be read")
            ));
            return;
        }
        let form = CapsEdit {
            per_run: option_number(caps.caps.per_run_usd),
            per_day: option_number(caps.caps.per_day_usd),
            field: 0,
            error: None,
        };
        self.overlay = Overlay::Spend {
            scroll,
            form: Some(form),
        };
        self.dirty = true;
    }
}

fn option_number(value: Option<f64>) -> String {
    value.map(|number| number.to_string()).unwrap_or_default()
}
