use crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::work::creator::CreatorPane;

impl App {
    pub(super) fn key_creator(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if self.work.creator.pane.reads_plans() && self.key_creator_plan(key) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.leave_creator(),
            KeyCode::Char('1') => self.set_creator_pane(CreatorPane::Jobs),
            KeyCode::Char('2') => self.set_creator_pane(CreatorPane::Queue),
            KeyCode::Char('3') => self.set_creator_pane(CreatorPane::Workflows),
            KeyCode::Char('4') => self.set_creator_pane(CreatorPane::Plan),
            KeyCode::Char('5') => self.set_creator_pane(CreatorPane::Check),
            KeyCode::Char('6') => self.set_creator_pane(CreatorPane::Style),
            KeyCode::Tab => self.cycle_creator_pane(),
            KeyCode::Char('r') => self.dispatch_creator_refresh(),
            KeyCode::Down | KeyCode::Char('j') => self.move_creator_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_creator_selection(-1),
            KeyCode::Char('c') if self.work.creator.pane == CreatorPane::Jobs => {
                self.dispatch_creator_cancel_job();
            }
            KeyCode::Char('f') if self.work.creator.pane == CreatorPane::Queue => {
                self.work.creator.cycle_state_filter();
            }
            KeyCode::Char('p') if self.work.creator.pane == CreatorPane::Queue => {
                self.work.creator.cycle_platform_filter();
            }
            KeyCode::Char('a') if self.work.creator.pane == CreatorPane::Queue => {
                self.dispatch_creator_approve();
            }
            KeyCode::Char('v') if self.work.creator.pane == CreatorPane::Queue => {
                self.dispatch_creator_preflight();
            }
            KeyCode::Char('x') if self.work.creator.pane == CreatorPane::Queue => {
                self.dispatch_creator_cancel_item();
            }
            KeyCode::Char('e') if self.work.creator.pane == CreatorPane::Queue => {
                self.dispatch_creator_export_item();
            }
            KeyCode::Enter if self.work.creator.pane == CreatorPane::Workflows => {
                self.dispatch_creator_run_workflow(None);
            }
            _ => {}
        }
    }

    pub(super) fn set_creator_pane(&mut self, pane: CreatorPane) {
        self.work.creator.pane = pane;
        self.work.creator.plan.land_on_waiting = false;
        if pane.reads_plans() {
            self.ensure_creator_plan_data();
        }
        if pane == CreatorPane::Jobs && self.work.creator.has_active_jobs() {
            self.start_creator_stream_if_needed();
        }
    }

    fn cycle_creator_pane(&mut self) {
        let next = match self.work.creator.pane {
            CreatorPane::Jobs => CreatorPane::Queue,
            CreatorPane::Queue => CreatorPane::Workflows,
            CreatorPane::Workflows => CreatorPane::Plan,
            CreatorPane::Plan => CreatorPane::Check,
            CreatorPane::Check => CreatorPane::Style,
            CreatorPane::Style => CreatorPane::Jobs,
        };
        self.set_creator_pane(next);
    }

    fn move_creator_selection(&mut self, delta: isize) {
        match self.work.creator.pane {
            CreatorPane::Jobs => {
                let len = self.work.creator.jobs.len();
                self.work.creator.job_selected = step(self.work.creator.job_selected, delta, len);
            }
            CreatorPane::Queue => {
                let len = self.work.creator.filtered_queue().len();
                self.work.creator.queue_selected =
                    step(self.work.creator.queue_selected, delta, len);
            }
            CreatorPane::Workflows => {
                let len = self.work.creator.workflows.len();
                self.work.creator.workflow_selected =
                    step(self.work.creator.workflow_selected, delta, len);
            }
            CreatorPane::Plan | CreatorPane::Check | CreatorPane::Style => {
                self.move_creator_plan_selection(delta);
            }
        }
    }
}

pub(super) fn step(current: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    if delta < 0 {
        current.saturating_sub((-delta) as usize)
    } else {
        (current + delta as usize).min(len - 1)
    }
}
