mod changed;

use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::{Problem, RunDetail, RunSummary};
use crate::transcript::{Item, ItemKind};
use crate::work::approval::ApprovalView;
use crate::work::private::{PRIVATE_FRAME_LABEL, PrivateModelView};

impl App {
    pub fn open_private_chat(&mut self) {
        if self.screen == Screen::PrivateChat {
            return;
        }
        self.work.return_screen = self.screen;
        self.screen = Screen::PrivateChat;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.composer_clear();
        self.composer_expanded = false;
        self.stream_focus = None;
        self.private.open(true);
        let bot_id = self.main_bot_id();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchPrivateModel {
                bot_id,
                provider: None,
                model: None,
            });
        } else {
            self.private.loading_model = false;
            self.private.model_error = Some("Channel is not connected".to_string());
        }
        self.dispatch_refresh_work();
        self.dirty = true;
    }

    pub fn refresh_private_model(&mut self) {
        self.private.loading_model = true;
        self.private.model_error = None;
        let bot_id = self.main_bot_id();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchPrivateModel {
                bot_id,
                provider: None,
                model: None,
            });
        } else {
            self.private.loading_model = false;
            self.private.model_error = Some("Channel is not connected".to_string());
        }
        self.dirty = true;
    }

    pub fn close_private_chat(&mut self) {
        if let Some(run_id) = self.private.active_run().map(|run| run.id.clone())
            && let Some(tx) = &self.worker_tx
        {
            let _ = tx.send(WorkerCommand::CancelRun { run_id });
        }
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::TrackPrivateRun { run_id: None });
        }
        let ids: Vec<String> = self
            .private_approvals()
            .iter()
            .map(|approval| approval.id.clone())
            .collect();
        let run_ids: Vec<String> = self
            .private
            .run_id()
            .map(|id| vec![id.to_string()])
            .unwrap_or_default();
        self.work
            .approvals
            .retain(|approval| !run_ids.iter().any(|run_id| run_id == &approval.run_id));
        for run_id in &run_ids {
            self.work.details.remove(run_id);
            self.details_rev = self.details_rev.wrapping_add(1);
            self.work.detail_errors.remove(run_id);
        }
        for id in ids {
            self.work.inflight.remove(&id);
            self.work.refusals.remove(&id);
            self.approval_attention.remove(&id);
        }
        self.deferred_stream.retain(|record| {
            !record
                .get("run_id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| run_ids.iter().any(|run_id| run_id == id))
        });
        if self.deferred_stream.is_empty() {
            self.deferred_stream_since = None;
        }
        self.private.close();
        self.composer_clear();
        self.composer_expanded = false;
        self.overlay = Overlay::None;
        self.focus = Focus::Composer;
        self.stream_focus = None;
        self.collapsed.clear();
        self.compact_expanded.clear();
        let target = self.work.return_screen;
        self.screen = if target == Screen::PrivateChat {
            Screen::Chat
        } else {
            target
        };
        self.set_notice(format!("{PRIVATE_FRAME_LABEL} · closed; nothing was saved"));
        self.dirty = true;
    }

    pub fn dispatch_private_send(&mut self, prompt: String) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if self.private.active_run().is_some() || self.private.sending {
            self.set_notice("a private run is already active; wait for it to finish");
            return;
        }
        if self.private.loading_model || !self.private.model_loaded {
            self.set_notice("private model state is not ready; nothing was sent");
            return;
        }
        if let Some(error) = &self.private.model_error {
            self.set_notice(format!(
                "private model unavailable: {error}; nothing was sent"
            ));
            return;
        }
        let Some(model) = self.private.model.clone() else {
            self.set_notice("private model state is missing; nothing was sent");
            return;
        };
        let Some(tx) = self.worker_tx.clone() else {
            self.set_notice("Channel is not connected");
            return;
        };
        let bot_id = self.main_bot_id();
        self.composer_clear();
        self.composer_expanded = false;
        self.private.start_run(prompt.clone());
        self.focus = Focus::Composer;
        self.stream_focus = None;
        let _ = tx.send(WorkerCommand::StartPrivateRun {
            prompt,
            bot_id,
            provider: model.provider,
            model: model.model,
        });
        self.dirty = true;
    }

    pub fn apply_private_model(&mut self, result: Result<PrivateModelView, Problem>) {
        self.private.loading_model = false;
        match result {
            Ok(view) => {
                self.private.model = Some(view);
                self.private.model_error = None;
                self.private.model_loaded = true;
            }
            Err(problem) => {
                self.private.model = None;
                self.private.model_error = Some(problem.text());
                self.private.model_loaded = false;
            }
        }
        self.dirty = true;
    }

    pub fn apply_private_run_created(&mut self, result: Result<RunSummary, Problem>) {
        self.private.sending = false;
        match result {
            Ok(run) => {
                let run_id = run.id.clone();
                self.private.apply_created(run);
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::TrackPrivateRun {
                        run_id: Some(run_id.clone()),
                    });
                    let _ = tx.send(WorkerCommand::Subscribe { run_id, after: 0 });
                }
                self.dispatch_refresh_work();
            }
            Err(problem) => {
                let prompt = self.private.prompt.clone();
                self.private.run = None;
                if self.composer.is_empty() && !prompt.is_empty() {
                    self.set_composer(prompt);
                }
                self.set_notice(format!("private send failed: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    pub fn apply_private_detail(&mut self, run_id: String, result: Result<RunDetail, Problem>) {
        if self.private.run_id() != Some(run_id.as_str()) {
            return;
        }
        match result {
            Ok(detail) => {
                self.private.apply_detail(detail.clone());
                self.work.details.insert(run_id.clone(), detail);
                self.details_rev = self.details_rev.wrapping_add(1);
                self.work.detail_errors.remove(&run_id);
                self.refresh_spend_store_records();
            }
            Err(problem) => {
                self.private.read_failed = true;
                self.work.detail_errors.insert(run_id, problem.text());
            }
        }
        self.refresh_spend_snapshot();
        self.dirty = true;
    }

    pub fn apply_private_sse_record(&mut self, value: &serde_json::Value) {
        let Some(current_id) = self.private.run_id().map(str::to_string) else {
            return;
        };
        let run_id = value
            .get("run_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(current_id.as_str());
        if run_id != current_id {
            return;
        }
        let focused = self.focused_private_approval();
        self.private.push_stream_record(value.clone());
        if let Some(id) = focused {
            self.refocus_private_approval(&id);
        }
        self.dirty = true;
    }

    fn focused_private_approval(&self) -> Option<String> {
        if self.focus != Focus::Stream {
            return None;
        }
        self.with_private_timeline(|items| {
            let index = self
                .private
                .stream_focus
                .unwrap_or(items.len().saturating_sub(1));
            match items.get(index).map(|item| &item.kind) {
                Some(ItemKind::Approval(id)) => Some(id.clone()),
                _ => None,
            }
        })
    }

    fn refocus_private_approval(&mut self, id: &str) {
        let index = self.with_private_timeline(|items| {
            items
                .iter()
                .position(|item| matches!(&item.kind, ItemKind::Approval(found) if found == id))
        });
        if let Some(index) = index {
            self.focus = Focus::Stream;
            self.private.stream_focus = Some(index);
        }
    }

    pub fn apply_private_sse_state(&mut self, value: &serde_json::Value) {
        let Some(current_id) = self.private.run_id().map(str::to_string) else {
            return;
        };
        let run_id = value
            .get("run_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(current_id.as_str());
        if run_id != current_id {
            return;
        }
        let state = value
            .get("state")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let terminal = value.get("terminal").and_then(serde_json::Value::as_bool);
        let changed = self.private_state_changed(value);
        if let Some(run) = &mut self.private.run {
            if let Some(state) = &state {
                run.state = state.clone();
            }
            if let Some(terminal) = terminal {
                run.terminal = terminal;
            }
            if let Some(serde_json::Value::String(id)) = value.get("pending_approval_id") {
                run.pending_approval_id = Some(id.clone());
            }
        }
        if terminal == Some(true) {
            self.private.cancel_requested = false;
            self.notice = None;
            self.refresh_spend_store_records();
            self.refresh_spend_snapshot();
            self.dispatch_refresh_work();
            self.dispatch_refresh_spend();
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::TrackPrivateRun {
                    run_id: Some(current_id),
                });
            }
        } else if changed {
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::TrackPrivateRun {
                    run_id: Some(current_id),
                });
            }
            self.dispatch_refresh_work();
        }
        self.dirty = true;
    }

    pub fn apply_private_run_cancelled(&mut self, run: &RunSummary) -> bool {
        let Some(current) = &mut self.private.run else {
            return false;
        };
        if current.id != run.id {
            return false;
        }
        self.private.cancel_requested = false;
        current.state = run.state.clone();
        current.terminal = run.terminal;
        if run.terminal {
            current.stop_reason = run.stop_reason.clone();
            current.ended_at = run.ended_at.clone();
        }
        self.set_notice(format!("stop requested: {}", run.state));
        true
    }

    pub fn private_approvals(&self) -> Vec<ApprovalView> {
        let Some(run_id) = self.private.run_id() else {
            return Vec::new();
        };
        self.work
            .approvals
            .iter()
            .filter(|approval| approval.run_id == run_id)
            .cloned()
            .collect()
    }

    pub fn private_timeline(&self) -> Vec<Item> {
        self.with_private_timeline(|items| items.to_vec())
    }

    pub(crate) fn augment_private_timeline(&self, items: &mut Vec<Item>) {
        let mut existing: std::collections::HashSet<String> = items
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::Approval(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for approval in self.private_approvals() {
            if !existing.insert(approval.id.clone()) {
                continue;
            }
            items.push(Item {
                kind: ItemKind::Approval(approval.id.clone()),
                time: Some(approval.requested_short()),
            });
        }
    }

    pub fn focus_private_approval(&mut self, approval_id: &str) -> bool {
        let found = self.with_private_timeline(|items| {
            items.iter().position(|item| match &item.kind {
                ItemKind::Approval(id) => id == approval_id,
                _ => false,
            })
        });
        if let Some(index) = found {
            self.focus = Focus::Stream;
            self.private.stream_focus = Some(index);
            true
        } else {
            false
        }
    }
}
