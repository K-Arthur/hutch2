use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::{BotView, RunSummary};
use crate::work::chats::{chat_by_id, public_chats, runs_in_chat};
use crate::work::presence::{Presence, presence_for};

impl App {
    pub fn main_bot_id(&self) -> String {
        self.main_bot
            .as_ref()
            .map(|bot| bot.id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "default".to_string())
    }

    pub fn bot_by_id(&self, bot_id: &str) -> Option<&BotView> {
        self.bots
            .iter()
            .find(|bot| bot.id == bot_id)
            .or_else(|| self.main_bot.as_ref().filter(|bot| bot.id == bot_id))
    }

    pub fn chats(&self) -> Vec<crate::work::chats::Chat> {
        crate::app::chat_cache::cached_chats(self)
    }

    pub fn public_chats(&self) -> Vec<crate::work::chats::Chat> {
        public_chats(&self.chats())
    }

    pub fn current_chat(&self) -> Option<crate::work::chats::Chat> {
        chat_by_id(&self.chats(), &self.active_chat_id).cloned()
    }

    pub fn current_chat_handoff(&self) -> Option<crate::work::chats::Handoff> {
        self.current_chat().and_then(|chat| chat.handoff)
    }

    pub fn presence_for_bot(&self, bot_id: &str) -> Presence {
        presence_for(bot_id, &self.runs, &self.work.approvals)
    }

    pub fn refresh_chats(&self) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshChats);
        }
    }

    pub fn open_chat(&mut self, chat_id: &str) {
        let chats = self.chats();
        let Some(chat) = chat_by_id(&chats, chat_id).cloned() else {
            self.set_notice(format!("chat {chat_id} is not in the channel snapshot"));
            return;
        };
        if chat.is_private() {
            self.overlay = Overlay::None;
            self.set_notice(crate::work::chats::PRIVATE_LABEL);
            return;
        }
        // Queued and refused messages belong to the chat they were typed in; opening
        // the chat you are already in keeps them.
        if self.active_chat_id != chat.id {
            self.clear_outgoing();
        }
        self.active_chat_id = chat.id.clone();
        self.active_bot_id = chat.bot_id.clone();
        self.work.t6.reset_question_ui();
        self.overlay = Overlay::None;
        self.notice = None;
        self.screen = Screen::Chat;
        self.focus = Focus::Composer;
        let latest = runs_in_chat(&chat, &self.runs).into_iter().next().cloned();
        self.apply_chat_latest(latest);
        self.remember_tab(&chat.id);
        self.mark_active_tab_seen();
        self.refresh_chats();
        self.dirty = true;
    }

    pub fn open_approval_moment(&mut self, approval_id: &str) -> bool {
        let Some(approval) = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.id == approval_id)
            .cloned()
        else {
            self.set_notice(format!(
                "approval {approval_id} is not in the channel snapshot"
            ));
            return false;
        };
        let run_id = approval.run_id.clone();
        self.open_run_chat(&run_id);
        self.overlay = Overlay::None;
        if approval.state != "pending" {
            self.set_notice(format!("approval {approval_id} is {}", approval.state));
            return true;
        }
        if self.focus_approval_item(approval_id) {
            self.set_notice(format!("approval {approval_id} · waiting on you"));
        } else {
            self.work.pending_focus_approval = Some(approval_id.to_string());
            self.focus = Focus::Composer;
            self.set_notice(format!("approval {approval_id} · waiting on you"));
        }
        true
    }

    pub fn open_run_chat(&mut self, run_id: &str) {
        let Some(run) = self.runs.iter().find(|run| run.id == run_id).cloned() else {
            self.set_notice(format!("run {run_id} is not in the channel snapshot"));
            return;
        };
        let chat_id = self
            .chats()
            .into_iter()
            .find(|chat| chat.run_ids.iter().any(|id| id == run_id))
            .map(|chat| chat.id);
        if let Some(chat_id) = chat_id {
            self.open_chat(&chat_id);
        }
        if self.current_run.as_ref().map(|current| current.id.as_str()) != Some(run_id) {
            self.active_bot_id = run.bot_id.clone();
            self.screen = Screen::Chat;
            self.overlay = Overlay::None;
            self.focus = Focus::Composer;
            self.clear_outgoing();
            self.load_chat_run(run);
            self.dirty = true;
        }
    }

    fn apply_chat_latest(&mut self, run: Option<RunSummary>) {
        self.stream_focus = None;
        self.collapsed.clear();
        self.stream_error = None;
        self.cancel_requested = false;
        self.composer_clear();
        self.history_index = None;
        match run {
            Some(run) => self.load_chat_run(run),
            None => {
                self.current_run = None;
                self.detail = None;
                self.records.clear();
                self.tool_calls.clear();
                self.chat_prompt.clear();
            }
        }
    }

    fn load_chat_run(&mut self, run: RunSummary) {
        let run_id = run.id.clone();
        self.chat_prompt = run.prompt.clone();
        self.current_run = Some(run.clone());
        self.detail = self.work.details.get(&run_id).cloned();
        self.records.clear();
        self.tool_calls.clear();
        if let Some(detail) = self.detail.clone() {
            self.merge_current_detail(detail);
        }
        let after = self
            .records
            .iter()
            .filter_map(|record| record.get("run_seq").and_then(|value| value.as_u64()))
            .max()
            .unwrap_or(0) as u32;
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchRunDetail {
                run_id: run_id.clone(),
            });
            if !run.terminal {
                let _ = tx.send(WorkerCommand::Subscribe { run_id, after });
            }
        }
    }

    pub fn new_chat_bots(&self) -> Vec<BotView> {
        if !self.bots.is_empty() {
            return self.bots.clone();
        }
        self.main_bot.clone().into_iter().collect()
    }

    pub fn choose_new_chat(&mut self, selected: usize) {
        let bots = self.new_chat_bots();
        let Some(bot) = bots.get(selected).cloned() else {
            return;
        };
        self.open_new_chat_with(&bot.id);
    }

    pub fn open_new_chat_with(&mut self, bot_id: &str) {
        if self.bot_by_id(bot_id).is_none() {
            self.set_notice(format!("bot {bot_id} is not in the channel snapshot"));
            return;
        }
        if self.active_run().is_some() || self.sending {
            self.set_notice("a run is active; stop it before starting a new chat");
            return;
        }
        self.active_bot_id = bot_id.to_string();
        self.active_chat_id = if bot_id == self.main_bot_id() {
            "main".to_string()
        } else {
            format!("new:{bot_id}")
        };
        self.overlay = Overlay::None;
        self.screen = Screen::Chat;
        self.focus = Focus::Composer;
        self.clear_outgoing();
        self.apply_chat_latest(None);
        let label = self.bot_label(bot_id);
        self.set_notice(format!("new chat with {label}"));
    }

    pub fn bot_label(&self, bot_id: &str) -> String {
        self.bot_by_id(bot_id)
            .map(|bot| bot.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| bot_id.to_string())
    }

    fn remember_return(&mut self) {
        if matches!(self.screen, Screen::Start | Screen::FirstRun | Screen::Chat) {
            self.work.return_screen = self.screen;
        }
    }

    pub fn open_assistants(&mut self, selected_bot: Option<&str>) {
        self.remember_return();
        self.screen = Screen::Assistants;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        let index = selected_bot
            .and_then(|id| self.bots.iter().position(|bot| bot.id == id))
            .unwrap_or(0);
        self.work.roster_selected = index.min(self.bots.len().saturating_sub(1));
        self.work.abc.show_archived = false;
        self.refresh_agents();
        self.dispatch_refresh_work();
        self.dirty = true;
    }

    pub fn open_all_bots(&mut self) {
        self.remember_return();
        self.screen = Screen::AllBots;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.allbots_selected = 0;
        self.dispatch_refresh_work();
        self.refresh_chats();
        self.dirty = true;
    }

    pub fn open_runs(&mut self) {
        self.remember_return();
        self.screen = Screen::Runs;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.runs_selected = 0;
        self.dispatch_refresh_work();
        self.refresh_chats();
        self.dirty = true;
    }

    pub fn pending_approval_for_bot(&self, bot_id: &str) -> Option<String> {
        self.work
            .approvals
            .iter()
            .find(|approval| {
                approval.state == "pending"
                    && self
                        .runs
                        .iter()
                        .any(|run| run.bot_id == bot_id && run.id == approval.run_id)
            })
            .map(|approval| approval.id.clone())
    }
}
