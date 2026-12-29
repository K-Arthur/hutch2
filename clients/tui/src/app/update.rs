use super::*;
use crate::app::computer::ComputerPart;
use crate::events::AppEvent;

mod setup;
mod shell;
mod sse;
mod t4;

impl App {
    pub fn update(&mut self, event: AppEvent) {
        if self.defer_stream_event(&event) {
            return;
        }
        self.flush_stream_before(&event);
        self.dispatch(event);
        if self.screen == Screen::Chat {
            self.mark_active_tab_seen();
            if self.stream_focus.is_some() {
                let count = self
                    .with_timeline(|items| crate::input::stream_nav::new_below_count(self, items));
                self.work.t6.stream_new_below = count;
            } else {
                self.work.t6.stream_new_below = 0;
            }
        }
        self.maybe_send_queued();
        self.dirty = true;
    }

    fn dispatch(&mut self, event: AppEvent) {
        match event {
            event @ (AppEvent::FocusGained
            | AppEvent::Status(_)
            | AppEvent::DefaultBot(_)
            | AppEvent::Bots(_)
            | AppEvent::Providers(_)
            | AppEvent::Brief(_)
            | AppEvent::Digest(_)
            | AppEvent::FeedInstructions(_)
            | AppEvent::FeedInstructionsSaved(_)
            | AppEvent::FeedInstructionsRestored(_)
            | AppEvent::DaemonStarted(_)
            | AppEvent::DaemonStopped(_)
            | AppEvent::DaemonRestarted(_)
            | AppEvent::Runs(_)
            | AppEvent::Detail(_)) => self.dispatch_shell_event(event),
            AppEvent::Input(_) => {}
            AppEvent::Abc(event) => self.apply_abc(event),
            AppEvent::Caps(result) => self.apply_caps(result),
            AppEvent::RunDetail { run_id, result } => self.route_run_detail(run_id, result),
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
            AppEvent::RunCreated(result) => self.apply_run_created(result),
            AppEvent::PrivateModel(result) => self.apply_private_model(result),
            AppEvent::PrivateRunCreated(result) => self.apply_private_run_created(result),
            AppEvent::RunCancelled(result) => self.apply_run_cancelled(result),
            AppEvent::BotRenamed(result) => self.apply_bot_renamed(result),
            AppEvent::BotModelUpdated(result) => self.apply_bot_model_updated(result),
            AppEvent::BotPatched(result) => self.apply_bot_patched(result, "bot updated"),
            AppEvent::BotCreated(result) => self.apply_bot_created(result),
            AppEvent::Setup(result) => self.apply_setup(result),
            AppEvent::ProviderConnected(result) => self.apply_provider_connected(result),
            AppEvent::ProviderKeyChecked { provider, result } => self.key_checked(provider, result),
            AppEvent::ProviderKeyRemoved { provider, result } => self.key_removed(provider, result),
            AppEvent::LocalProbed(result) => self.apply_local_probed(result),
            AppEvent::LocalConnected(result) => self.apply_local_connected(result),
            AppEvent::WorkspaceSet(result) => self.apply_workspace_set(result),
            AppEvent::MainBotCreated(result) => self.apply_main_bot_created(result),
            AppEvent::Exported { format, result } => self.apply_exported(&format, result),
            AppEvent::SseRecord(value) => self.route_sse_record(&value),
            AppEvent::SseState(value) => self.route_sse_state(&value),
            AppEvent::SseError { run_id, message } => self.apply_sse_error(run_id, message),
            AppEvent::VoiceStarted(result) => self.apply_voice_started(result),
            AppEvent::VoiceStopped(result) => self.apply_voice_stopped(result),
            AppEvent::VoiceAction(result) => self.apply_voice_action(result),
            AppEvent::VoiceEvent { name, data } => self.apply_voice_event(&name, &data),
            event => self.dispatch_creator_event(event),
        }
    }

    fn dispatch_creator_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::CreatorSnapshot(result) => self.apply_creator_snapshot(result),
            AppEvent::CreatorMediaEvent { name, data } => {
                self.apply_creator_media_event(&name, &data);
            }
            AppEvent::CreatorAction(result) => self.apply_creator_action(result),
            AppEvent::CreatorPlanSnapshot(result) => self.apply_creator_plan_snapshot(result),
            AppEvent::CreatorPlanOutcome(result) => self.apply_creator_plan_outcome(result),
            AppEvent::SkillsAction { verb, result } => self.apply_skills_action(&verb, result),
            AppEvent::RoutineFiles(result) => self.apply_routine_files(result),
            AppEvent::RoutineChanged { id, verb, result } => {
                self.apply_routine_changed(&id, &verb, result)
            }
            AppEvent::RoutineHistory { id, result } => self.apply_routine_history(&id, result),
            AppEvent::Hooks(result) => self.apply_hooks(result),
            AppEvent::RoutineSaved(result) => self.apply_routine_saved(result),
            AppEvent::RoutinePreview(result) => self.apply_routine_preview(result),
            AppEvent::HookTokenIssued(result) => self.apply_hook_token_issued(result),
            AppEvent::HookTokenRevoked(result) => self.apply_hook_token_revoked(result),
            AppEvent::ComputerDiagnostics(result) => {
                self.apply_computer(ComputerPart::Diagnostics, result)
            }
            AppEvent::ComputerSessions(result) => {
                self.apply_computer(ComputerPart::Sessions, result)
            }
            AppEvent::ComputerAccess(result) => self.apply_computer(ComputerPart::Access, result),
            AppEvent::ComputerChanged { verb, result } => {
                self.apply_computer_changed(&verb, result)
            }
            AppEvent::ApprovalPicture(id, result) => self.picture(id, result),
            AppEvent::ComputerScreen(result) => self.apply_computer_screen(result),
            _ => {}
        }
    }

    fn dispatch_shell_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::FocusGained => self.dispatch_refresh_all(),
            AppEvent::Status(result) => self.apply_status(result),
            AppEvent::DefaultBot(result) => self.apply_default_bot(result),
            AppEvent::Bots(result) => self.apply_bots(result),
            AppEvent::Providers(result) => self.apply_providers(result),
            AppEvent::Brief(result) => self.apply_brief(result),
            AppEvent::Digest(result) => self.apply_digest(result),
            AppEvent::FeedInstructions(result) => self.apply_feed_instructions(result),
            AppEvent::FeedInstructionsSaved(result) => self.apply_feed_instructions_saved(result),
            AppEvent::FeedInstructionsRestored(result) => {
                self.apply_feed_instructions_restored(result)
            }
            AppEvent::DaemonStarted(result) => self.apply_daemon_started(result),
            AppEvent::DaemonStopped(result) => self.apply_daemon_stopped(result),
            AppEvent::DaemonRestarted(result) => self.apply_daemon_restarted(result),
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
            _ => {}
        }
    }

    fn apply_caps(&mut self, result: Result<crate::model::CapsView, crate::model::Problem>) {
        match result {
            Ok(caps) => self.caps = Some(caps),
            Err(problem) => self.set_notice(format!("caps unavailable: {}", problem.text())),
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
                self.work.t6.reset_question_ui();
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
                let active_chat = self.active_chat_id.clone();
                self.remember_tab(&active_chat);
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::Subscribe {
                        run_id: run.id.clone(),
                        after: 0,
                    });
                }
            }
            Err(problem) => {
                let prompt = self.awaiting_run.take().unwrap_or_default();
                if !prompt.is_empty() {
                    self.fail_send(prompt, problem.text());
                }
                self.set_notice(format!("send failed: {}", problem.text()));
            }
        }
    }

    fn apply_run_cancelled(&mut self, result: Result<RunSummary, crate::model::Problem>) {
        if let Ok(run) = &result
            && self.apply_private_run_cancelled(run)
        {
            return;
        }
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
        self.details_rev = self.details_rev.wrapping_add(1);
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
        if value.get("run_seq").and_then(Value::as_u64).is_none() {
            return;
        }
        let record_type = value
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string);
        if !crate::record_order::insert_unique_record(&mut self.records, value.clone()) {
            return;
        }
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
