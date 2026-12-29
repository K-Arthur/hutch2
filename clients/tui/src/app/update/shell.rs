use super::*;

impl App {
    pub(super) fn apply_spend_result(
        &mut self,
        result: Result<SpendSummary, crate::model::Problem>,
    ) {
        match result {
            Ok(spend) => {
                self.spend = Some(spend);
                self.spend_error = None;
            }
            Err(problem) => self.spend_error = Some(problem.text()),
        }
    }

    pub(super) fn apply_default_bot(&mut self, result: Result<BotView, crate::model::Problem>) {
        match result {
            Ok(bot) => {
                if bot.id == "default" || self.main_bot.is_none() {
                    self.main_bot = Some(bot);
                }
                self.bots_error = None;
            }
            Err(problem) => self.bots_error = Some(problem.text()),
        }
    }

    pub(super) fn apply_bots(&mut self, result: Result<Vec<BotView>, crate::model::Problem>) {
        match result {
            Ok(bots) => {
                if let Some(default) = bots.iter().find(|bot| bot.id == "default") {
                    self.main_bot = Some(default.clone());
                }
                self.bots = bots;
                self.bots_error = None;
                if self.screen == Screen::Models {
                    self.refresh_models();
                }
                if self.screen == Screen::Routines {
                    self.refresh_routines_view();
                }
                if self.screen == Screen::Providers {
                    self.refresh_providers_view();
                }
                if self.screen == Screen::Computer && self.work.computer.access.is_none() {
                    self.refresh_computer_access();
                }
            }
            Err(problem) => self.bots_error = Some(problem.text()),
        }
    }

    pub(super) fn apply_providers(&mut self, result: Result<ProviderKeys, crate::model::Problem>) {
        match result {
            Ok(providers) => {
                self.providers = Some(providers);
                self.providers_error = None;
                if self.screen == Screen::Providers {
                    self.refresh_providers_view();
                }
            }
            Err(problem) => self.providers_error = Some(problem.text()),
        }
    }

    pub(super) fn apply_status(&mut self, result: Result<DaemonStatus, crate::model::Problem>) {
        match result {
            Ok(status) => {
                self.channel_connected = true;
                self.channel_error = None;
                let running = status.is_running();
                self.status = Some(status);
                if running && self.screen == Screen::Start && self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
            }
            Err(problem) => {
                self.channel_connected = false;
                self.status = None;
                self.channel_error = Some(problem.text());
            }
        }
    }

    pub(super) fn apply_daemon_started(
        &mut self,
        result: Result<DaemonStatus, crate::model::Problem>,
    ) {
        self.daemon_starting = false;
        match result {
            Ok(status) => {
                self.channel_connected = true;
                self.channel_error = None;
                self.status = Some(status.clone());
                if status.is_running() && self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                self.notice = None;
            }
            Err(problem) if problem.code == "already_running" => {
                // The daemon refuses a start while its supervisor is ready,
                // starting or restarting, and an engine that crashed is
                // reported as `crashed` while it is being restarted. Which of
                // those it is, only the refreshed status says.
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(crate::events::WorkerCommand::RefreshStatus);
                    self.set_notice(
                        "the engine is already running or restarting; checking its state",
                    );
                } else {
                    self.set_notice("the engine is already running or restarting");
                }
            }
            Err(problem) => self.set_notice(format!("start failed: {}", problem.text())),
        }
    }

    pub(super) fn apply_daemon_stopped(
        &mut self,
        result: Result<DaemonStatus, crate::model::Problem>,
    ) {
        self.daemon_starting = false;
        match result {
            Ok(status) => {
                self.status = Some(status.clone());
                self.set_notice(format!("engine: {}", status.word));
            }
            Err(problem) => self.set_notice(format!("stop failed: {}", problem.text())),
        }
    }

    pub(super) fn apply_daemon_restarted(
        &mut self,
        result: Result<DaemonStatus, crate::model::Problem>,
    ) {
        self.daemon_starting = false;
        match result {
            Ok(status) => {
                self.channel_connected = true;
                self.channel_error = None;
                self.status = Some(status.clone());
                self.dispatch_refresh_all();
                self.set_notice(format!("engine restarted: {}", status.word));
            }
            Err(problem) => self.set_notice(format!("restart failed: {}", problem.text())),
        }
    }
}
