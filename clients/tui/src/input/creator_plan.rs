//! Keys for panes 4 to 6 of the Creator screen. Letters decide; Enter never
//! approves, and nothing here runs from a timer or an event.

use crossterm::event::{KeyCode, KeyEvent};

use super::creator::step;
use crate::app::App;
use crate::work::creator::CreatorPane;
use crate::work::creator_flow::PlanDecision;

impl App {
    /// Returns true when the key was used by the plan, check or style pane.
    pub(super) fn key_creator_plan(&mut self, key: KeyEvent) -> bool {
        let KeyCode::Char(ch) = key.code else {
            return matches!(key.code, KeyCode::Enter);
        };
        match (self.work.creator.pane, ch) {
            (CreatorPane::Plan, 'd') => self.decide_plan(PlanDecision::ApproveDraft),
            (CreatorPane::Plan, 'a') => self.decide_plan(PlanDecision::ApproveFinal),
            (CreatorPane::Plan, 'x') => self.decide_plan(PlanDecision::Reject),
            (CreatorPane::Plan, 't') => self.toggle_plan_row(),
            (CreatorPane::Plan, '[') => self.step_plan(-1),
            (CreatorPane::Plan, ']') => self.step_plan(1),
            (CreatorPane::Plan | CreatorPane::Check, 'n') => self.dispatch_nle_export(None),
            (CreatorPane::Check, 'v') => self.dispatch_delivery_check(None),
            (CreatorPane::Check, 'i') => self.resolve_selected_finding("dismissed_intentional"),
            (CreatorPane::Check, 'm') => self.resolve_selected_finding("confirmed_defect"),
            (CreatorPane::Check, 'u') => self.resolve_selected_finding("pending"),
            (CreatorPane::Check, 'q') => self.queue_verified_drafts(),
            (CreatorPane::Style, 's') => self.toggle_selected_rule_severity(),
            (CreatorPane::Style, 'x') => self.remove_selected_rule(),
            (_, 'r') => {
                self.dispatch_creator_refresh();
                self.dispatch_creator_plan_refresh();
            }
            _ => return false,
        }
        true
    }

    fn step_plan(&mut self, delta: isize) {
        let view = &mut self.work.creator.plan;
        view.plan_index = step(view.plan_index, delta, view.plans.len());
        view.row_selected = 0;
        view.clamp();
    }

    pub(super) fn move_creator_plan_selection(&mut self, delta: isize) {
        let view = &mut self.work.creator.plan;
        match self.work.creator.pane {
            CreatorPane::Plan => {
                let rows = view.current().map_or(0, |plan| plan.rows().len());
                view.row_selected = step(view.row_selected, delta, rows);
            }
            CreatorPane::Check => {
                let findings = view.qc.as_ref().map_or(0, |qc| qc.findings.len());
                view.finding_selected = step(view.finding_selected, delta, findings);
            }
            _ => {
                let rules = view.style.as_ref().map_or(0, |style| style.rules.len());
                view.rule_selected = step(view.rule_selected, delta, rules);
            }
        }
    }
}
