use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus, Overlay};
use crate::work::{ActivityPane, RunPane};

impl App {
    pub(super) fn key_activity(&mut self, key: KeyEvent, _ctrl: bool, _alt: bool) {
        if self.work.rule_confirm.is_some() {
            match key.code {
                KeyCode::Char('y') => self.dispatch_revoke_selected_rule(),
                KeyCode::Esc => self.work.rule_confirm = None,
                _ => {}
            }
            return;
        }
        if key.code == KeyCode::Esc {
            self.return_from_sub_screen();
            return;
        }
        if key.code == KeyCode::Tab {
            self.work.activity_focus = match self.work.activity_focus {
                ActivityPane::Stream => ActivityPane::Rules,
                ActivityPane::Rules => ActivityPane::Stream,
            };
            self.focus = match self.work.activity_focus {
                ActivityPane::Stream => Focus::ActivityStream,
                ActivityPane::Rules => Focus::RulesList,
            };
            return;
        }
        if let KeyCode::Char(digit @ ('1'..='4' | '6')) = key.code
            && self.work.activity_focus == ActivityPane::Rules
        {
            self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
            return;
        }
        match self.work.activity_focus {
            ActivityPane::Stream => self.activity_stream_key(key),
            ActivityPane::Rules => self.activity_rules_key(key),
        }
    }

    fn activity_stream_key(&mut self, key: KeyEvent) {
        let count = self.activity().len();
        if count == 0 {
            return;
        }
        let current = self.work.activity_selected.min(count - 1);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.activity_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.activity_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End => self.work.activity_selected = count - 1,
            KeyCode::Char('G') | KeyCode::Home => self.work.activity_selected = 0,
            KeyCode::PageUp => self.work.activity_selected = current.saturating_sub(5),
            KeyCode::PageDown => self.work.activity_selected = (current + 5).min(count - 1),
            KeyCode::Enter | KeyCode::Char('o') => {
                let entries = self.activity();
                if let Some(run_id) = entries.get(current).and_then(|entry| entry.run_id.clone()) {
                    self.open_run_detail(&run_id);
                }
            }
            _ => {}
        }
    }

    fn activity_rules_key(&mut self, key: KeyEvent) {
        let count = self.work.rules.len();
        if count == 0 {
            return;
        }
        let current = self.work.rule_selected.min(count - 1);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.rule_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.rule_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End => self.work.rule_selected = count - 1,
            KeyCode::Char('G') | KeyCode::Home => self.work.rule_selected = 0,
            KeyCode::PageUp => self.work.rule_selected = current.saturating_sub(5),
            KeyCode::PageDown => self.work.rule_selected = (current + 5).min(count - 1),
            KeyCode::Enter | KeyCode::Char('e') => self.open_rule_edit(),
            KeyCode::Char('x') => {
                let rule = self.work.rules.get(current);
                match rule {
                    Some(rule) if rule.state == "active" => {
                        self.work.rule_confirm = Some(rule.id.clone());
                    }
                    Some(_) => self.set_notice("rule is not active and cannot be revoked"),
                    None => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_run_detail(&mut self, key: KeyEvent, _ctrl: bool, _alt: bool) {
        if key.code == KeyCode::Esc {
            self.return_from_sub_screen();
            return;
        }
        if key.code == KeyCode::Tab {
            self.work.run_focus = match self.work.run_focus {
                RunPane::Steps => RunPane::Receipts,
                RunPane::Receipts => RunPane::Steps,
            };
            self.focus = match self.work.run_focus {
                RunPane::Steps => Focus::RunSteps,
                RunPane::Receipts => Focus::Receipts,
            };
            return;
        }
        if key.code == KeyCode::Char('v') {
            if let Some(run_id) = self
                .work
                .run_detail_run
                .clone()
                .or_else(|| self.current_run_id())
            {
                self.overlay = Overlay::RunRecord { run_id, scroll: 0 };
            }
            return;
        }
        if key.code == KeyCode::Char('r') {
            self.work.run_focus = RunPane::Receipts;
            self.focus = Focus::Receipts;
            return;
        }
        match self.work.run_focus {
            RunPane::Steps => self.run_steps_key(key),
            RunPane::Receipts => self.run_receipts_key(key),
        }
    }

    fn run_steps_key(&mut self, key: KeyEvent) {
        let Some(run_id) = self
            .work
            .run_detail_run
            .clone()
            .or_else(|| self.current_run_id())
        else {
            return;
        };
        let Some(view) = self.run_detail_view(&run_id) else {
            return;
        };
        let count = view.approvals.len() + view.steps.len();
        if count == 0 {
            return;
        }
        let current = self.work.step_selected.min(count - 1);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.step_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.step_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End => self.work.step_selected = count - 1,
            KeyCode::Char('G') | KeyCode::Home => self.work.step_selected = 0,
            KeyCode::PageUp => self.work.step_selected = current.saturating_sub(5),
            KeyCode::PageDown => self.work.step_selected = (current + 5).min(count - 1),
            KeyCode::Enter | KeyCode::Char('o') => self.open_step_record(&view, current),
            _ => {}
        }
    }

    fn open_step_record(&mut self, view: &crate::work::run::RunDetailView, index: usize) {
        if let Some(record) = view.approvals.get(index) {
            self.open_approval_record(&record.approval_id);
            return;
        }
        let step_index = index.saturating_sub(view.approvals.len());
        let Some(step) = view.steps.get(step_index) else {
            return;
        };
        if let Some(receipt_id) = &step.receipt_id {
            self.overlay = Overlay::Receipt {
                run_id: view.run_id.clone(),
                receipt_id: receipt_id.clone(),
                scroll: 0,
            };
        } else {
            self.overlay = Overlay::RunRecord {
                run_id: view.run_id.clone(),
                scroll: 0,
            };
        }
    }

    fn run_receipts_key(&mut self, key: KeyEvent) {
        let Some(run_id) = self
            .work
            .run_detail_run
            .clone()
            .or_else(|| self.current_run_id())
        else {
            return;
        };
        let Some(view) = self.run_detail_view(&run_id) else {
            return;
        };
        let count = view.receipts.len();
        if count == 0 {
            return;
        }
        let current = self.work.receipt_selected.min(count - 1);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.receipt_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.receipt_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End => self.work.receipt_selected = count - 1,
            KeyCode::Char('G') | KeyCode::Home => self.work.receipt_selected = 0,
            KeyCode::PageUp => self.work.receipt_selected = current.saturating_sub(5),
            KeyCode::PageDown => self.work.receipt_selected = (current + 5).min(count - 1),
            KeyCode::Enter | KeyCode::Char('o') => {
                if let Some(receipt) = view.receipts.get(current) {
                    self.overlay = Overlay::Receipt {
                        run_id: view.run_id.clone(),
                        receipt_id: receipt.receipt_id.clone(),
                        scroll: 0,
                    };
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_coding(&mut self, key: KeyEvent, _ctrl: bool, _alt: bool) {
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.diff_scroll = self.work.diff_scroll.saturating_add(1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.diff_scroll = self.work.diff_scroll.saturating_sub(1);
            }
            KeyCode::PageDown => {
                self.work.diff_scroll = self.work.diff_scroll.saturating_add(5);
            }
            KeyCode::PageUp => {
                self.work.diff_scroll = self.work.diff_scroll.saturating_sub(5);
            }
            KeyCode::Char('g') | KeyCode::End => {
                self.work.diff_scroll = usize::MAX / 4;
            }
            KeyCode::Char('G') | KeyCode::Home => self.work.diff_scroll = 0,
            KeyCode::Enter | KeyCode::Char('o') => {
                if let Some(run_id) = self.work.diff_run.clone().or_else(|| self.current_run_id()) {
                    self.overlay = Overlay::FullDiff { run_id, scroll: 0 };
                }
            }
            KeyCode::Char('r') => {
                if let Some(run_id) = self.work.diff_run.clone().or_else(|| self.current_run_id()) {
                    self.open_run_detail(&run_id);
                }
            }
            _ => {}
        }
    }
}
