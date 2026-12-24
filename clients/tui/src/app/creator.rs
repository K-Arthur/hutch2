//! App state transitions and slash command dispatch for Creator Studio.

use serde_json::Value;

use crate::app::{App, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::creator::{CreatorPane, CreatorSnapshot};
use crate::work::time::rfc3339_after;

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
        self.dirty = true;
    }

    pub fn apply_creator_action(&mut self, result: Result<String, Problem>) {
        match result {
            Ok(message) => self.set_notice(message),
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

    pub fn dispatch_creator_approve(&mut self, approved: bool) {
        let filtered = self.work.creator.filtered_queue();
        let Some(item) = filtered.get(self.work.creator.queue_selected) else {
            return;
        };
        let (plan_id, item_id) = (item.plan_id.clone(), item.item_id.clone());
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorApproveItem {
                plan_id,
                item_id,
                approved,
            });
        }
    }

    pub fn dispatch_creator_draft_item(&mut self) {
        let filtered = self.work.creator.filtered_queue();
        let Some(item) = filtered.get(self.work.creator.queue_selected) else {
            return;
        };
        let (plan_id, item_id) = (item.plan_id.clone(), item.item_id.clone());
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorDraftItem { plan_id, item_id });
        }
    }

    pub fn dispatch_creator_cancel_draft(&mut self) {
        let filtered = self.work.creator.filtered_queue();
        let Some(item) = filtered.get(self.work.creator.queue_selected) else {
            return;
        };
        let (plan_id, item_id) = (item.plan_id.clone(), item.item_id.clone());
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::CreatorCancelDraft { plan_id, item_id });
        }
    }

    pub fn dispatch_creator_export_item(&mut self) {
        let filtered = self.work.creator.filtered_queue();
        let Some(item) = filtered.get(self.work.creator.queue_selected) else {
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
                _ => self.open_creator(None),
            },
        }
    }
}
