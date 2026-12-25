use super::*;

fn is_slash_command(trimmed: &str) -> bool {
    trimmed.starts_with('/')
        && !trimmed.contains('\n')
        && (!trimmed.contains(' ')
            || trimmed.starts_with("/export ")
            || trimmed.starts_with("/studio ")
            || trimmed.starts_with("/creator ")
            || trimmed.starts_with("/workflow ")
            || trimmed.starts_with("/check ")
            || trimmed.starts_with("/nle ")
            || trimmed.starts_with("/hardno ")
            || trimmed.starts_with("/skills "))
}

impl App {
    pub fn dispatch_send(&mut self, prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if is_slash_command(&trimmed) {
            self.execute_slash_command(&trimmed);
            return;
        }
        if self.active_run().is_some() || self.sending {
            if self.queue.is_some() {
                // One place in the queue: never replace a message that is waiting, and
                // keep what was typed so nothing is lost.
                self.set_notice("a message is already queued: send, edit or cancel it first");
                return;
            }
            self.queue = Some(trimmed);
            self.composer_clear();
            self.composer_expanded = false;
            self.set_notice("message queued for when the run ends (click it, then e to edit or delete to cancel)");
            return;
        }
        let Some(tx) = self.worker_tx.clone() else {
            self.set_notice("Channel is not connected");
            return;
        };
        let (bot_id, prompt) = self.resolve_send_target(&trimmed);
        let persistent = self.persistent_for_bot(&bot_id);
        self.failed_send = None;
        self.composer_clear();
        self.composer_expanded = false;
        self.history_index = None;
        self.work.t6.mention_dismissed = false;
        self.work.t6.reset_question_ui();
        self.history.push(prompt.clone());
        self.chat_prompt = prompt.clone();
        self.awaiting_run = Some(trimmed.clone());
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
        let _ = tx.send(WorkerCommand::SendPrompt {
            prompt,
            bot_id,
            persistent,
        });
        self.dirty = true;
    }

    fn persistent_for_bot(&self, bot_id: &str) -> bool {
        self.bots
            .iter()
            .find(|bot| bot.id == bot_id)
            .or_else(|| self.main_bot.as_ref().filter(|bot| bot.id == bot_id))
            .and_then(|bot| bot.model.as_ref())
            .is_some_and(|model| model.persistent)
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

    pub fn dispatch_connect_provider_key(&mut self) {
        let key = self.setup_input.trim().to_string();
        if key.is_empty() {
            self.set_notice("Paste a provider key first");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let provider = self.setup_provider().0.to_string();
        self.setup_input.clear();
        self.setup_mode = SetupMode::Idle;
        let _ = tx.send(WorkerCommand::ConnectProviderKey { provider, key });
        self.set_notice("connecting the provider; this sends one small test prompt");
        self.dirty = true;
    }

    pub fn selected_provider_id(&self) -> Option<String> {
        self.work
            .providers_view
            .as_ref()
            .and_then(|view| view.providers.get(self.work.providers_selected))
            .map(|provider| provider.id.clone())
    }

    pub fn dispatch_check_provider(&mut self) {
        let Some(provider) = self.selected_provider_id() else {
            self.set_notice("no configured provider selected");
            return;
        };
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::CheckProviderKey {
            provider: provider.clone(),
        });
        self.set_notice(format!("checking the stored key for {provider}"));
        self.dirty = true;
    }

    pub fn dispatch_remove_provider(&mut self) {
        let Some(provider) = self.selected_provider_id() else {
            self.set_notice("no configured provider selected");
            return;
        };
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::RemoveProviderKey {
            provider: provider.clone(),
        });
        self.set_notice(format!("removing the stored key for {provider}"));
        self.dirty = true;
    }

    pub fn dispatch_probe_local(&mut self) {
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let provider = self.setup_local().0.to_string();
        self.setup_local_models.clear();
        self.setup_mode = SetupMode::Local;
        let _ = tx.send(WorkerCommand::ProbeLocalModel { provider });
        self.set_notice("looking for a running local server");
        self.dirty = true;
    }

    pub fn dispatch_connect_local(&mut self, model: String) {
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let provider = self.setup_local().0.to_string();
        let _ = tx.send(WorkerCommand::ConnectLocalModel { provider, model });
        self.set_notice("connecting the local model; this sends one short test prompt");
        self.dirty = true;
    }

    pub fn dispatch_set_workspace(&mut self) {
        let path = self.setup_input.trim().to_string();
        if path.is_empty() {
            self.set_notice("Type an existing folder path first");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        self.setup_input.clear();
        self.setup_mode = SetupMode::Idle;
        let _ = tx.send(WorkerCommand::SetWorkspace { path });
        self.dirty = true;
    }

    pub fn dispatch_create_main_bot(&mut self) {
        let name = self.rename_input.trim().to_string();
        if name.is_empty() {
            self.set_notice("Type a name for the main assistant");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::CreateMainBot { name });
        self.set_notice("creating the main assistant");
        self.dirty = true;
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
        // A refused message is dealt with first, so the queue never sends on top of it.
        if self.sending
            || self.active_run().is_some()
            || self.failed_send.is_some()
            || self.worker_tx.is_none()
        {
            return;
        }
        if let Some(prompt) = self.queue.take() {
            // Sending clears the composer, which holds whatever is being typed ahead.
            let draft = self.composer.clone();
            self.dispatch_send(prompt);
            if !draft.is_empty() {
                self.set_composer(draft);
            }
        }
    }
}
