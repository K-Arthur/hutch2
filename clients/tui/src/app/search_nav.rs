use crate::app::{App, Focus, Overlay, Screen};
use crate::model::RunSummary;
use crate::work::search::{SearchTarget, load_memory, search_all};

impl App {
    pub fn open_history(&mut self) {
        self.remember_return_for_search();
        self.screen = Screen::History;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.history_filter.clear();
        self.work.history_selected = 0;
        self.dispatch_refresh_work();
        self.refresh_chats();
        self.dirty = true;
    }

    fn remember_return_for_search(&mut self) {
        if matches!(self.screen, Screen::Start | Screen::FirstRun | Screen::Chat) {
            self.work.return_screen = self.screen;
        }
    }

    pub fn history_chats(&self) -> Vec<crate::work::chats::Chat> {
        let needle = self.work.history_filter.trim().to_lowercase();
        self.public_chats()
            .into_iter()
            .filter(|chat| {
                if needle.is_empty() {
                    return true;
                }
                let bot_name = self
                    .bot_by_id(&chat.bot_id)
                    .map(|bot| bot.name.clone())
                    .unwrap_or_default();
                let haystack = format!(
                    "{} {} {} {}",
                    bot_name,
                    chat.title,
                    crate::work::search::origin_label(&chat.origin),
                    self.chat_state_text(chat)
                )
                .to_lowercase();
                haystack.contains(&needle)
            })
            .collect()
    }

    pub fn open_search(&mut self) {
        self.remember_return_for_search();
        self.screen = Screen::Search;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.search_query.clear();
        self.work.search_selected = 0;
        self.refresh_memory();
        self.refresh_search();
        self.dispatch_refresh_work();
        self.refresh_chats();
        self.dirty = true;
    }

    pub fn refresh_memory(&mut self) {
        match load_memory(&self.app_data, &self.bots) {
            Ok(docs) => {
                self.work.memory_docs = docs;
                self.work.memory_error = None;
            }
            Err(error) => {
                self.work.memory_docs.clear();
                self.work.memory_error = Some(error);
            }
        }
    }

    pub fn refresh_search(&mut self) {
        let result = search_all(
            &self.work.search_query,
            &self.runs,
            &self.work.details,
            &self.bots,
            &self.main_bot_id(),
            &self.work.memory_docs,
        );
        let count = result.flat().len();
        self.work.search_result = result;
        self.work.search_selected = if count == 0 {
            0
        } else {
            self.work.search_selected.min(count - 1)
        };
    }

    pub fn choose_search_target(&mut self, target: SearchTarget) {
        match target {
            SearchTarget::Chat(chat_id) => self.open_chat(&chat_id),
            SearchTarget::Bot(bot_id) => self.open_assistants(Some(&bot_id)),
            SearchTarget::Run(run_id) => self.open_run_detail(&run_id),
            SearchTarget::Memory(index) => {
                if index < self.work.memory_docs.len() {
                    self.overlay = Overlay::Memory { index, scroll: 0 };
                }
            }
        }
    }

    pub fn activate_search(&mut self) {
        let target = self
            .work
            .search_result
            .flat()
            .get(self.work.search_selected)
            .map(|hit| hit.target.clone());
        if let Some(target) = target {
            self.choose_search_target(target);
        }
    }

    pub fn all_bots_runs(&self) -> Vec<RunSummary> {
        let mut ids = std::collections::BTreeSet::new();
        for chat in self.public_chats() {
            ids.extend(chat.run_ids.iter().cloned());
        }
        self.runs
            .iter()
            .filter(|run| ids.contains(&run.id))
            .filter(|run| match self.work.t6.allbots_filter {
                crate::work::AllBotsFilter::All => true,
                crate::work::AllBotsFilter::Active => !run.terminal,
                crate::work::AllBotsFilter::NeedsYou => run.state == "waiting_approval",
                crate::work::AllBotsFilter::Errors => {
                    matches!(run.state.as_str(), "failed" | "interrupted")
                }
            })
            .cloned()
            .collect()
    }

    pub fn selected_all_bots_run(&self) -> Option<RunSummary> {
        let runs = self.all_bots_runs();
        if runs.is_empty() {
            return None;
        }
        runs.get(self.work.allbots_selected.min(runs.len() - 1))
            .cloned()
    }

    pub fn open_handoff_items(&mut self) {
        let Some(chat) = self.current_chat() else {
            self.set_notice("no hand-off card in this chat");
            return;
        };
        if chat.handoff.is_none() {
            self.set_notice("no hand-off card in this chat");
            return;
        }
        self.overlay = Overlay::HandoffItems {
            chat_id: chat.id,
            scroll: 0,
        };
    }
}
