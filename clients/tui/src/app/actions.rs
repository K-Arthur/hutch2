use super::*;

impl App {
    pub fn dispatch_send(&mut self, prompt: String) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if self.active_run().is_some() || self.sending {
            self.queue = Some(prompt);
            self.composer.clear();
            self.composer_expanded = false;
            self.set_notice("message queued for when the run ends");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let bot_id = self
            .main_bot
            .as_ref()
            .map(|bot| bot.id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "default".to_string());
        self.composer.clear();
        self.composer_expanded = false;
        self.history_index = None;
        self.history.push(prompt.clone());
        self.chat_prompt = prompt.clone();
        self.awaiting_run = Some(prompt.clone());
        self.sending = true;
        self.screen = Screen::Chat;
        self.current_run = None;
        self.detail = None;
        self.records.clear();
        self.tool_calls.clear();
        self.stream_focus = None;
        self.collapsed.clear();
        self.cancel_requested = false;
        self.stream_error = None;
        self.focus = Focus::Composer;
        let _ = tx.send(WorkerCommand::SendPrompt { prompt, bot_id });
        self.dirty = true;
    }

    pub fn dispatch_cancel(&mut self) {
        let Some(run) = self.active_run() else {
            return;
        };
        if self.cancel_requested {
            return;
        }
        let run_id = run.id.clone();
        if let Some(tx) = &self.worker_tx {
            self.cancel_requested = true;
            let _ = tx.send(WorkerCommand::CancelRun { run_id });
            self.set_notice("stopping the run");
        }
    }

    pub fn dispatch_start_daemon(&mut self) {
        if self.daemon_starting {
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        self.daemon_starting = true;
        let _ = tx.send(WorkerCommand::StartDaemon);
        self.dirty = true;
    }

    pub fn dispatch_refresh_all(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshAll);
        }
    }

    pub fn dispatch_rename(&mut self) {
        let name = self.rename_input.trim().to_string();
        if name.is_empty() {
            self.set_notice("Type a name before saving");
            return;
        }
        if self.main_bot.as_ref().is_some_and(|bot| !bot.configured) {
            self.set_notice("blocked: the main bot is implicit until a configured bot exists");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let bot_id = self
            .main_bot
            .as_ref()
            .map(|bot| bot.id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "default".to_string());
        let _ = tx.send(WorkerCommand::RenameBot { bot_id, name });
    }

    pub(super) fn maybe_send_queued(&mut self) {
        if self.sending || self.active_run().is_some() {
            return;
        }
        if let Some(prompt) = self.queue.take() {
            self.dispatch_send(prompt);
        }
    }
}
