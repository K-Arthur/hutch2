//! App state transitions and slash command dispatch for Creator Studio.

use serde_json::Value;

use crate::app::{App, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::creator::{CreatorPane, CreatorQueueItem, CreatorSnapshot};
use crate::work::creator_actions::{approve_steps, cancel_action};
use crate::work::time::{now_secs, parse_rfc3339_secs, rfc3339_after};

/// The slot to schedule into: the post's own slot while it is still ahead,
/// otherwise five minutes from now.
fn slot_for(item: &CreatorQueueItem) -> String {
    match parse_rfc3339_secs(&item.scheduled_for) {
        Some(at) if at > now_secs() => item.scheduled_for.clone(),
        _ => rfc3339_after(300),
    }
}

impl App {
    pub fn open_creator(&mut self, pane: Option<CreatorPane>) {
        if !matches!(self.screen, Screen::Creator) {
            self.remember_creator_return();
        }
        if let Some(target) = pane {
            self.work.creator.pane = target;
        }
        self.screen = Screen::Creator;
        self.overlay = Overlay::None;
        self.notice = None;
        self.dispatch_creator_refresh();
        if self.work.creator.pane.reads_plans() {
            self.ensure_creator_plan_data();
        } else if pane.is_none() {
            // `/studio` lands on a plan that is waiting for the person.
            self.work.creator.plan.land_on_waiting = true;
            self.dispatch_creator_plan_refresh();
        }
        self.dirty = true;
    }

    fn remember_creator_return(&mut self) {
        if matches!(self.screen, Screen::Start | Screen::FirstRun | Screen::Chat) {
            self.work.return_screen = self.screen;
        }
    }

    pub fn leave_creator(&mut self) {
        self.stop_creator_stream();
        self.screen = self.work.return_screen;
        self.dirty = true;
    }

    pub fn stop_creator_stream(&mut self) {
        if self.work.creator.stream_active {
            self.work.creator.stream_active = false;
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::CreatorStreamStop);
            }
        }
    }

    pub fn dispatch_creator_refresh(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorRefresh);
        }
    }

    pub fn apply_creator_snapshot(&mut self, result: Result<CreatorSnapshot, Problem>) {
        match result {
            Ok(snapshot) => {
                self.work.creator.apply_snapshot(snapshot);
                if self.screen == Screen::Creator && self.work.creator.has_active_jobs() {
                    self.start_creator_stream_if_needed();
                } else {
                    self.stop_creator_stream();
                }
                self.check_tracked_job();
            }
            Err(problem) => {
                self.work.creator.error = Some(problem.text());
                self.set_notice(format!("creator studio unavailable: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    pub fn start_creator_stream_if_needed(&mut self) {
        if self.work.creator.stream_active {
            return;
        }
        if let Some(tx) = &self.worker_tx {
            self.work.creator.stream_active = true;
            let _ = tx.send(WorkerCommand::CreatorStreamStart { after: 0 });
        }
    }

    pub fn apply_creator_media_event(&mut self, name: &str, data: &Value) {
        if name == "media.transport" {
            self.work.creator.stream_active = false;
            if let Some(msg) = data.get("message").and_then(Value::as_str) {
                self.set_notice(format!("media stream: {msg}"));
            }
            return;
        }
        self.work.creator.apply_media_event(name, data);
        if !self.work.creator.has_active_jobs() {
            self.stop_creator_stream();
        }
        self.check_tracked_job();
        self.dirty = true;
    }

    pub fn apply_creator_action(&mut self, result: Result<String, Problem>) {
        match result {
            Ok(message) => self.set_notice(message),
            Err(problem) if problem.code == "preflight_blocked" => {
                self.set_notice(problem.message);
            }
            Err(problem) => self.set_notice(format!("creator action failed: {}", problem.text())),
        }
        self.dirty = true;
    }

    pub fn dispatch_creator_cancel_job(&mut self) {
        let Some(job) = self.work.creator.jobs.get(self.work.creator.job_selected) else {
            return;
        };
        if !job.is_active() {
            self.set_notice("selected render job is not active");
            return;
        }
        let job_id = job.job_id.clone();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorCancelJob {
                job_id: job_id.clone(),
            });
            self.set_notice(format!("cancelling {job_id}"));
        }
    }

    /// Approve and schedule the selected post. A post that already went out is
    /// explained here, without a daemon call.
    pub fn dispatch_creator_approve(&mut self) {
        let Some(item) = self.work.creator.selected_item() else {
            return;
        };
        if let Err(reason) = approve_steps(&item.state) {
            self.set_notice(reason);
            return;
        }
        let command = WorkerCommand::CreatorApproveItem {
            plan_id: item.plan_id.clone(),
            item_id: item.item_id.clone(),
            state: item.state.clone(),
            slot: slot_for(item),
        };
        self.send_creator_command(command, "checking pre-flight, then approving");
    }

    /// Cancel the selected post: release a scheduled slot, or delete an earlier draft.
    pub fn dispatch_creator_cancel_item(&mut self) {
        let Some(item) = self.work.creator.selected_item() else {
            return;
        };
        if let Err(reason) = cancel_action(&item.state) {
            self.set_notice(reason);
            return;
        }
        let command = WorkerCommand::CreatorCancelItem {
            plan_id: item.plan_id.clone(),
            item_id: item.item_id.clone(),
            state: item.state.clone(),
        };
        self.send_creator_command(command, "cancelling");
    }

    /// Run the daemon's pre-flight on the selected post and report it.
    pub fn dispatch_creator_preflight(&mut self) {
        let Some(item) = self.work.creator.selected_item() else {
            return;
        };
        let command = WorkerCommand::CreatorPreflightItem {
            plan_id: item.plan_id.clone(),
            item_id: item.item_id.clone(),
        };
        self.send_creator_command(command, "checking pre-flight");
    }

    fn send_creator_command(&mut self, command: WorkerCommand, notice: &str) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(command);
            self.set_notice(notice);
        }
    }

    pub fn dispatch_creator_export_item(&mut self) {
        let Some(item) = self.work.creator.selected_item() else {
            return;
        };
        let (plan_id, item_id) = (item.plan_id.clone(), item.item_id.clone());
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorExportItem { plan_id, item_id });
        }
    }

    pub fn dispatch_creator_run_workflow(&mut self, template: Option<&str>) {
        let tpl = template
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                self.work
                    .creator
                    .workflows
                    .get(self.work.creator.workflow_selected)
                    .map(|w| w.id.clone())
            })
            .unwrap_or_else(|| "launch_pipeline".to_string());
        let start = rfc3339_after(300);
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorRunWorkflow {
                template: tpl.clone(),
                campaign: format!("TUI {tpl}"),
                start,
            });
            self.set_notice(format!("running workflow {tpl}"));
        }
    }

    pub fn execute_creator_slash(&mut self, cmd: &str) {
        if self.execute_creator_plan_slash(cmd) {
            return;
        }
        let mut parts = cmd.split_whitespace();
        let head = parts.next().unwrap_or("");
        let arg = parts.next();
        match head {
            "/render" => self.open_creator(Some(CreatorPane::Jobs)),
            "/queue" => self.open_creator(Some(CreatorPane::Queue)),
            "/workflow" => {
                self.open_creator(Some(CreatorPane::Workflows));
                if let Some(tpl) = arg {
                    self.dispatch_creator_run_workflow(Some(tpl));
                }
            }
            _ => match arg {
                Some("jobs" | "render") => self.open_creator(Some(CreatorPane::Jobs)),
                Some("queue" | "calendar") => self.open_creator(Some(CreatorPane::Queue)),
                Some("workflows") => self.open_creator(Some(CreatorPane::Workflows)),
                Some("plan") => self.open_creator(Some(CreatorPane::Plan)),
                Some("check") => self.open_creator(Some(CreatorPane::Check)),
                Some("style") => self.open_creator(Some(CreatorPane::Style)),
                _ => self.open_creator(None),
            },
        }
    }
}
