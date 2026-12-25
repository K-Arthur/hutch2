//! App side of the Creator plan, delivery-check and style panes. The person's
//! decisions are built here from a key press and nowhere else: nothing on this
//! screen approves from an event, a timer or a stream.

use crate::app::App;
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::creator::CreatorPane;
use crate::work::creator_flow::{
    HardNoEdit, PlanDecision, PlanOutcome, PlanSnapshot, TrackedJob, allowed,
};

impl App {
    pub fn dispatch_creator_plan_refresh(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorPlanRefresh);
        }
    }

    /// Panes 4 to 6 read the daemon the first time they are opened.
    pub fn ensure_creator_plan_data(&self) {
        if !self.work.creator.plan.loaded {
            self.dispatch_creator_plan_refresh();
        }
    }

    pub fn apply_creator_plan_snapshot(&mut self, result: Result<PlanSnapshot, Problem>) {
        match result {
            Ok(snapshot) => {
                let plan = &mut self.work.creator.plan;
                plan.apply_snapshot(snapshot);
                let lands = plan.land_on_waiting && plan.waiting();
                plan.land_on_waiting = false;
                if lands && self.work.creator.pane == CreatorPane::Jobs {
                    self.work.creator.pane = CreatorPane::Plan;
                }
                if let Some(first) = self.work.creator.plan.errors.first() {
                    let text = format!("creator studio: could not read {first}");
                    self.set_notice(text);
                }
            }
            Err(problem) => {
                self.set_notice(format!("creator plans unavailable: {}", problem.text()))
            }
        }
        self.dirty = true;
    }

    pub fn apply_creator_plan_outcome(&mut self, result: Result<PlanOutcome, Problem>) {
        match result {
            Ok(PlanOutcome::Notice(text)) => self.set_notice(text),
            Ok(PlanOutcome::Rendering { job_id, notice }) => {
                self.work.creator.plan.tracked = Some(TrackedJob { job_id });
                self.set_notice(notice);
                self.dispatch_creator_refresh();
            }
            Ok(PlanOutcome::Checked { card, notice }) => {
                let plan = &mut self.work.creator.plan;
                let same = plan.qc.as_ref().is_some_and(|old| old.qc_id == card.qc_id);
                plan.qc = Some(card);
                if !same {
                    plan.finding_selected = 0;
                }
                plan.clamp();
                if self.work.creator.pane == CreatorPane::Plan {
                    self.work.creator.pane = CreatorPane::Check;
                }
                self.set_notice(notice);
            }
            Ok(PlanOutcome::Style { card, notice }) => {
                self.work.creator.plan.style = Some(card);
                self.work.creator.plan.clamp();
                self.set_notice(notice);
            }
            Err(problem) => self.set_notice(format!("creator action failed: {}", problem.text())),
        }
        self.dirty = true;
    }

    /// Checks a render the person approved, once, when it finishes.
    pub(crate) fn check_tracked_job(&mut self) {
        let Some(tracked) = self.work.creator.plan.tracked.clone() else {
            return;
        };
        let Some(job) = self
            .work
            .creator
            .jobs
            .iter()
            .find(|j| j.job_id == tracked.job_id)
        else {
            return;
        };
        match job.state.as_str() {
            "completed" if !job.output.is_empty() => {
                let command = WorkerCommand::CreatorDeliveryCheck {
                    path: job.output.clone(),
                    job_id: job.job_id.clone(),
                };
                self.work.creator.plan.tracked = None;
                self.send_plan_command(command, "render finished: checking it for delivery");
            }
            "failed" | "cancelled" => {
                let state = job.state.clone();
                let why = if job.error.is_empty() {
                    state.clone()
                } else {
                    job.error.clone()
                };
                self.work.creator.plan.tracked = None;
                self.set_notice(format!("render {state}: {why}"));
            }
            _ => {}
        }
    }

    pub(crate) fn send_plan_command(&mut self, command: WorkerCommand, notice: &str) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(command);
            self.set_notice(notice);
        }
    }

    /// `d`, `a` and `x` on the plan card.
    pub fn decide_plan(&mut self, requested: PlanDecision) {
        let Some(plan) = self.work.creator.plan.current() else {
            self.set_notice("no edit plan yet: ask Studio to plan a video");
            return;
        };
        let kind = match allowed(plan, requested) {
            Ok(kind) => kind,
            Err(reason) => {
                self.set_notice(reason);
                return;
            }
        };
        let command = WorkerCommand::CreatorPlanDecide {
            plan_id: plan.plan_id.clone(),
            project_id: plan.project_id.clone(),
            kind,
        };
        let notice = match kind {
            PlanDecision::Reject => "rejecting the plan",
            PlanDecision::ApproveDraft => "approving, then rendering a 480p draft",
            PlanDecision::ApproveFinal => "approving, then rendering the final",
            PlanDecision::RenderDraft => "rendering a 480p draft",
            PlanDecision::RenderFinal => "rendering the final",
        };
        self.send_plan_command(command, notice);
    }

    /// `t`: switch the selected cut or Short the other way and send it back
    /// as a requested change. The plan returns to waiting for approval.
    pub fn toggle_plan_row(&mut self) {
        let view = &self.work.creator.plan;
        let Some(plan) = view.current() else {
            return;
        };
        if plan.phase != crate::work::creator_plan::PlanPhase::NeedsYou {
            self.set_notice("only a plan that is waiting for you can be changed");
            return;
        }
        let Some(row) = plan.rows().get(view.row_selected).copied() else {
            return;
        };
        let command = WorkerCommand::CreatorPlanRevise {
            plan_id: plan.plan_id.clone(),
            base_plan_hash: plan.plan_hash.clone(),
            change: plan.toggle_change(row),
        };
        self.send_plan_command(command, "asking for the change");
    }

    pub fn dispatch_hard_no(&mut self, edit: HardNoEdit) {
        self.send_plan_command(
            WorkerCommand::CreatorHardNo { edit },
            "saving your hard-no rules",
        );
    }
}
