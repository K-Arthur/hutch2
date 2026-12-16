use super::*;
use crate::events::AppEvent;

mod setup;
mod sse;

impl App {
    pub fn update(&mut self, event: AppEvent) {
        self.dispatch(event);
        self.maybe_send_queued();
        self.dirty = true;
    }

    fn dispatch(&mut self, event: AppEvent) {
        match event {
            AppEvent::Input(_) => {}
            AppEvent::Status(result) => self.apply_status(result),
            AppEvent::DefaultBot(result) => self.apply_default_bot(result),
            AppEvent::Bots(result) => self.apply_bots(result),
            AppEvent::Providers(result) => self.apply_providers(result),
            AppEvent::Caps(result) => match result {
                Ok(caps) => self.caps = Some(caps),
                Err(problem) => self.set_notice(format!("caps unavailable: {}", problem.text())),
            },
            AppEvent::Runs(result) => match result {
                Ok(runs) => {
                    self.runs = runs;
                    self.refresh_spend_snapshot();
                }
                Err(problem) => self.set_notice(format!("runs unavailable: {}", problem.text())),
            },
            AppEvent::Detail(result) => match result {
                Ok(detail) => self.apply_detail(detail),
                Err(problem) => {
                    self.set_notice(format!("run detail unavailable: {}", problem.text()))
                }
            },
            AppEvent::RunDetail { run_id, result } => self.apply_run_detail_event(run_id, result),
            AppEvent::Details(results) => self.apply_details(results),
            AppEvent::Approvals(result) => self.apply_approvals(result),
            AppEvent::ApprovalDecided {
                approval_id,
                decision,
                key,
                result,
            } => self.apply_approval_decided(approval_id, decision, key, result),
            AppEvent::Rules(result) => self.apply_rules(result),
            AppEvent::RuleChanged { rule_id, result } => self.apply_rule_changed(rule_id, result),
            AppEvent::CapsUpdated(result) => self.apply_caps_updated(result),
            AppEvent::Spend(result) => self.apply_spend_result(result),
            AppEvent::Brief(result) => self.apply_brief(result),
            AppEvent::Digest(result) => self.apply_digest(result),
            AppEvent::DaemonStarted(result) => self.apply_daemon_started(result),
            AppEvent::RunCreated(result) => self.apply_run_created(result),
            AppEvent::RunCancelled(result) => self.apply_run_cancelled(result),
            AppEvent::BotRenamed(result) => self.apply_bot_renamed(result),
            AppEvent::BotModelUpdated(result) => self.apply_bot_model_updated(result),
            AppEvent::Setup(result) => self.apply_setup(result),
            AppEvent::ProviderConnected(result) => self.apply_provider_connected(result),
            AppEvent::LocalProbed(result) => self.apply_local_probed(result),
            AppEvent::LocalConnected(result) => self.apply_local_connected(result),
            AppEvent::WorkspaceSet(result) => self.apply_workspace_set(result),
            AppEvent::MainBotCreated(result) => self.apply_main_bot_created(result),
            AppEvent::SseRecord(value) => self.apply_sse_record(&value),
            AppEvent::SseState(value) => self.apply_sse_state(&value),
            AppEvent::SseError { run_id, message } => self.apply_sse_error(run_id, message),
        }
    }

    fn apply_spend_result(&mut self, result: Result<SpendSummary, crate::model::Problem>) {
        match result {
            Ok(spend) => {
                self.spend = Some(spend);
                self.spend_error = None;
            }
            Err(problem) => self.spend_error = Some(problem.text()),
        }
    }

    fn apply_default_bot(&mut self, result: Result<BotView, crate::model::Problem>) {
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

    fn apply_bots(&mut self, result: Result<Vec<BotView>, crate::model::Problem>) {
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
            }
            Err(problem) => self.bots_error = Some(problem.text()),
        }
    }

    fn apply_providers(&mut self, result: Result<ProviderKeys, crate::model::Problem>) {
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

    fn apply_status(&mut self, result: Result<DaemonStatus, crate::model::Problem>) {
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

    fn apply_daemon_started(&mut self, result: Result<DaemonStatus, crate::model::Problem>) {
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
            Err(problem) => self.set_notice(format!("start failed: {}", problem.text())),
        }
    }

    fn apply_run_created(&mut self, result: Result<RunSummary, crate::model::Problem>) {
        self.sending = false;
        match result {
            Ok(run) => {
                self.current_run = Some(run.clone());
                self.detail = None;
                self.records.clear();
                self.tool_calls.clear();
                self.stream_focus = None;
                self.collapsed.clear();
                self.stream_error = None;
                self.cancel_requested = false;
                self.awaiting_run = None;
                self.chat_prompt = run.prompt.clone();
                self.active_bot_id = run.bot_id.clone();
                self.active_chat_id = if run.bot_id == self.main_bot_id()
                    || run.bot_id == "default"
                    || run.bot_id == "hutch"
                {
                    "main".to_string()
                } else {
                    format!("run:{}", run.id)
                };
                self.screen = Screen::Chat;
                self.focus = Focus::Composer;
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::Subscribe {
                        run_id: run.id.clone(),
                        after: 0,
                    });
                }
            }
            Err(problem) => {
                let prompt = self.awaiting_run.take().unwrap_or_default();
                if !prompt.is_empty() && self.composer.is_empty() {
                    self.composer = prompt;
                }
                self.set_notice(format!("send failed: {}", problem.text()));
            }
        }
    }

    fn apply_run_cancelled(&mut self, result: Result<RunSummary, crate::model::Problem>) {
        match result {
            Ok(run) => {
                self.cancel_requested = false;
                if let Some(current) = &mut self.current_run
                    && current.id == run.id
                {
                    current.state = run.state.clone();
                    current.terminal = run.terminal;
                }
                self.set_notice(format!("stop requested: {}", run.state));
            }
            Err(problem) => {
                self.cancel_requested = false;
                self.set_notice(format!("stop failed: {}", problem.text()));
                if let Some(run) = &self.current_run
                    && let Some(tx) = &self.worker_tx
                {
                    let _ = tx.send(WorkerCommand::RefreshDetail {
                        run_id: run.id.clone(),
                    });
                }
            }
        }
    }

    fn apply_bot_renamed(&mut self, result: Result<BotView, crate::model::Problem>) {
        match result {
            Ok(bot) => {
                if bot.id == "default" {
                    self.main_bot = Some(bot.clone());
                }
                if let Some(existing) = self.bots.iter_mut().find(|item| item.id == bot.id) {
                    *existing = bot.clone();
                }
                self.rename_input.clear();
                self.set_notice(format!("main assistant is now {}", bot.name));
            }
            Err(problem) => self.set_notice(format!("rename failed: {}", problem.text())),
        }
    }

    fn apply_detail(&mut self, detail: RunDetail) {
        let run_id = detail.run.id.clone();
        self.work.details.insert(run_id.clone(), detail.clone());
        self.work.detail_errors.remove(&run_id);
        if let Some(current) = &self.current_run
            && current.id != detail.run.id
            && !current.terminal
        {
            self.refresh_spend_snapshot();
            return;
        }
        self.merge_current_detail(detail);
        self.work.refresh_batch_setting(&self.app_data);
        self.apply_pending_focus();
        self.refresh_spend_snapshot();
    }

    fn apply_sse_record(&mut self, value: &Value) {
        let Some(run) = &self.current_run else {
            return;
        };
        let run_id = run.id.clone();
        if value
            .get("run_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id != run_id)
        {
            return;
        }
        let Some(seq) = value.get("run_seq").and_then(Value::as_u64) else {
            return;
        };
        if self
            .records
            .iter()
            .any(|record| record_seq(record) == Some(seq))
        {
            return;
        }
        let record_type = value
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string);
        self.records.push(value.clone());
        sort_records(&mut self.records);
        if record_type.as_deref() == Some("run.ended") {
            let state = ended_state(value);
            if let Some(run) = &mut self.current_run {
                run.terminal = true;
                run.state = state.to_string();
                run.stop_reason = value
                    .get("payload")
                    .and_then(|payload| payload.get("stop_reason"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            self.cancel_requested = false;
            self.notice = None;
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::RefreshAll);
            }
        } else if record_type.as_deref() == Some("budget.tick")
            && let Some(tx) = &self.worker_tx
        {
            let _ = tx.send(WorkerCommand::RefreshDetail {
                run_id: run_id.clone(),
            });
        } else if matches!(
            record_type.as_deref(),
            Some("tool.executed" | "receipt.stored" | "standing_rule" | "approval.decided")
        ) {
            self.dispatch_refresh_work();
        }
    }

    fn apply_sse_state(&mut self, value: &Value) {
        let Some(run) = &self.current_run else {
            return;
        };
        if value
            .get("run_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id != run.id)
        {
            return;
        }
        let state = value
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_string);
        let terminal = value.get("terminal").and_then(Value::as_bool);
        let pending = value.get("pending_approval_id").cloned();
        if let Some(current) = &mut self.current_run {
            if let Some(state) = state {
                current.state = state;
            }
            if let Some(terminal) = terminal {
                current.terminal = terminal;
            }
            if let Some(Value::String(id)) = pending {
                current.pending_approval_id = Some(id);
            }
        }
        let state_name = self
            .current_run
            .as_ref()
            .map(|run| run.state.clone())
            .unwrap_or_default();
        if terminal == Some(true) {
            self.cancel_requested = false;
            self.notice = None;
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::RefreshAll);
            }
        } else if !state_name.is_empty() {
            if let Some(run) = &self.current_run
                && let Some(tx) = &self.worker_tx
            {
                let _ = tx.send(WorkerCommand::RefreshDetail {
                    run_id: run.id.clone(),
                });
            }
            self.dispatch_refresh_work();
        }
    }
}
fn record_seq(record: &Value) -> Option<u64> {
    record.get("run_seq").and_then(Value::as_u64)
}

fn sort_records(records: &mut [Value]) {
    records.sort_by_key(|record| record_seq(record).unwrap_or(0));
}

fn ended_state(record: &Value) -> &'static str {
    let payload = record.get("payload");
    let stop_reason = payload
        .and_then(|payload| payload.get("stop_reason"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let source = record
        .get("source")
        .and_then(|source| source.get("ref"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match (stop_reason, source) {
        ("error", "supervisor:interrupted") => "interrupted",
        ("end_turn", _) => "completed",
        ("cancelled", _) => "cancelled",
        _ => "failed",
    }
}
