use crate::app::{App, Focus, Overlay, Screen, SetupMode};
use serde_json::Value;

use crate::model::{BotView, ConnectResult, Problem, SetupView, WorkspaceResult};

impl App {
    pub(super) fn apply_setup(&mut self, result: Result<SetupView, Problem>) {
        match result {
            Ok(setup) => {
                if let Some(bot) = &setup.bot {
                    self.main_bot = Some(bot.clone());
                }
                let complete = setup.setup_complete;
                let first_hydration = self.setup.is_none();
                self.setup = Some(setup);
                self.setup_error = None;
                if complete && self.screen == Screen::FirstRun {
                    self.screen = Screen::Start;
                    self.focus = Focus::Composer;
                    self.set_notice("setup complete");
                } else if !complete
                    && first_hydration
                    && self.channel_connected
                    && self.screen == Screen::Start
                {
                    self.screen = Screen::FirstRun;
                    self.focus = Focus::Composer;
                }
            }
            Err(problem) => self.setup_error = Some(problem.text()),
        }
    }

    pub(super) fn apply_provider_connected(&mut self, result: Result<ConnectResult, Problem>) {
        self.provider_key_pending = false;
        match result {
            Ok(value) if value.connected => {
                self.setup_mode = SetupMode::Idle;
                self.setup_input.clear();
                self.setup_error = None;
                if matches!(self.overlay, Overlay::ProviderKey { .. }) {
                    self.overlay = Overlay::None;
                }
                let model = value.model.unwrap_or_else(|| "a model".to_string());
                self.refresh_providers_view();
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(crate::events::WorkerCommand::RefreshProviders);
                }
                self.set_notice(format!("connected: {} / {model}", value.provider));
            }
            Ok(value) => {
                let message = format!("{} did not report a connection", value.provider);
                if let Overlay::ProviderKey { error, .. } = &mut self.overlay {
                    *error = Some(message.clone());
                }
                self.set_notice(message);
            }
            Err(problem) => {
                if let Overlay::ProviderKey { error, .. } = &mut self.overlay {
                    *error = Some(format!("connect failed: {}", problem.text()));
                }
                self.set_notice(format!("connect failed: {}", problem.text()));
            }
        }
    }

    pub(super) fn key_checked(&mut self, provider: String, result: Result<Value, Problem>) {
        match result {
            Ok(view) => {
                let model = view
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or("the configured model");
                self.set_notice(format!(
                    "key check passed for {provider}: {model} is served and readable"
                ));
            }
            Err(problem) => self.set_notice(format!(
                "key check failed for {provider}: {}",
                problem.text()
            )),
        }
    }

    pub(super) fn key_removed(&mut self, provider: String, result: Result<Value, Problem>) {
        match result {
            Ok(view) => {
                let removed = view
                    .get("removed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.refresh_providers_view();
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(crate::events::WorkerCommand::RefreshProviders);
                }
                self.set_notice(if removed {
                    format!("removed the stored key for {provider}")
                } else {
                    format!("no stored key was found for {provider}")
                });
            }
            Err(problem) => {
                self.set_notice(format!("remove failed for {provider}: {}", problem.text()))
            }
        }
    }

    pub(super) fn apply_local_probed(&mut self, result: Result<ConnectResult, Problem>) {
        match result {
            Ok(value) if value.connected => self.apply_local_success(value),
            Ok(value) => {
                self.setup_local_models = value.models;
                if self.setup_local_models.is_empty() {
                    self.set_notice(format!(
                        "{} is running but serves no models",
                        value.provider
                    ));
                } else {
                    self.set_notice(format!(
                        "{} serves {} model(s); press a number to connect",
                        value.provider,
                        self.setup_local_models.len()
                    ));
                }
            }
            Err(problem) => self.set_notice(format!("local probe failed: {}", problem.text())),
        }
    }

    pub(super) fn apply_local_connected(&mut self, result: Result<ConnectResult, Problem>) {
        match result {
            Ok(value) if value.connected => self.apply_local_success(value),
            Ok(value) => self.set_notice(format!("{} did not report a connection", value.provider)),
            Err(problem) => self.set_notice(format!("local connect failed: {}", problem.text())),
        }
    }

    fn apply_local_success(&mut self, value: ConnectResult) {
        self.setup_mode = SetupMode::Idle;
        self.setup_local_models.clear();
        self.setup_input.clear();
        self.setup_error = None;
        let model = value.model.unwrap_or_else(|| "a model".to_string());
        self.set_notice(format!("connected: {} / {model}", value.provider));
    }

    pub(super) fn apply_workspace_set(&mut self, result: Result<WorkspaceResult, Problem>) {
        match result {
            Ok(value) => {
                self.setup_mode = SetupMode::Idle;
                self.setup_input.clear();
                self.set_notice(format!("workspace set to {}", value.workspace));
            }
            Err(problem) => self.set_notice(format!("workspace not set: {}", problem.text())),
        }
    }

    pub(super) fn apply_main_bot_created(&mut self, result: Result<BotView, Problem>) {
        match result {
            Ok(bot) => {
                self.main_bot = Some(bot.clone());
                if let Some(existing) = self.bots.iter_mut().find(|item| item.id == bot.id) {
                    *existing = bot.clone();
                } else {
                    self.bots.push(bot.clone());
                }
                self.rename_input.clear();
                self.setup_mode = SetupMode::Idle;
                self.set_notice(format!("main assistant is now {}", bot.name));
            }
            Err(problem) => self.set_notice(format!("create failed: {}", problem.text())),
        }
    }
}
