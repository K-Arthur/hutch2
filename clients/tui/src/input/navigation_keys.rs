use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::model::RunSummary;
use crate::work::RunPane;
use crate::work::chats::runs_in_chat;

impl App {
    pub(super) fn key_assistants(&mut self, key: KeyEvent) {
        let count = self.bots.len();
        let current = self.work.roster_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down if count > 0 => {
                self.work.roster_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.roster_selected = current.saturating_sub(1);
            }
            KeyCode::Char('l') | KeyCode::Right if count > 0 => {
                self.work.roster_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('h') | KeyCode::Left => {
                self.work.roster_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End if count > 0 => {
                self.work.roster_selected = count - 1;
            }
            KeyCode::Char('G') | KeyCode::Home => self.work.roster_selected = 0,
            KeyCode::PageDown if count > 0 => {
                self.work.roster_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.roster_selected = current.saturating_sub(5),
            KeyCode::Enter => {
                if let Some(bot) = self.bots.get(current) {
                    let bot_id = bot.id.clone();
                    self.open_new_chat_with(&bot_id);
                }
            }
            KeyCode::Char('c') => {
                if let Some(bot) = self.bots.get(current) {
                    let bot_id = bot.id.clone();
                    self.open_bot_settings(&bot_id);
                }
            }
            KeyCode::Char('n') => self.open_new_bot_overlay(),
            KeyCode::Char('a') => {
                if let Some(bot) = self.bots.get(current) {
                    let bot_id = bot.id.clone();
                    if let Some(approval_id) = self.pending_approval_for_bot(&bot_id) {
                        self.open_approval_record(&approval_id);
                    } else {
                        self.set_notice("no pending approval for this bot");
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_all_bots(&mut self, key: KeyEvent) {
        let runs = self.all_bots_runs();
        let count = runs.len();
        let current = self.work.allbots_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down if count > 0 => {
                self.work.allbots_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.allbots_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End if count > 0 => {
                self.work.allbots_selected = count - 1;
            }
            KeyCode::Char('G') | KeyCode::Home => self.work.allbots_selected = 0,
            KeyCode::PageDown if count > 0 => {
                self.work.allbots_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.allbots_selected = current.saturating_sub(5),
            KeyCode::Enter => {
                if let Some(run) = runs.get(current) {
                    self.open_run_detail(&run.id);
                }
            }
            KeyCode::Char('a') => self.review_run_approval(runs.get(current)),
            KeyCode::Char('1') => self.work.t6.allbots_filter = crate::work::AllBotsFilter::All,
            KeyCode::Char('2') => self.work.t6.allbots_filter = crate::work::AllBotsFilter::Active,
            KeyCode::Char('3') => {
                self.work.t6.allbots_filter = crate::work::AllBotsFilter::NeedsYou
            }
            KeyCode::Char('4') => self.work.t6.allbots_filter = crate::work::AllBotsFilter::Errors,
            KeyCode::Char('n') => {
                if let Some(run) = runs.get(current) {
                    let bot_id = run.bot_id.clone();
                    self.open_new_chat_with(&bot_id);
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_runs(&mut self, key: KeyEvent) {
        let runs = self.current_runs();
        let count = runs.len();
        let current = self.work.runs_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down if count > 0 => {
                self.work.runs_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.runs_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End if count > 0 => {
                self.work.runs_selected = count - 1;
            }
            KeyCode::Char('G') | KeyCode::Home => self.work.runs_selected = 0,
            KeyCode::PageDown if count > 0 => {
                self.work.runs_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.runs_selected = current.saturating_sub(5),
            KeyCode::Enter => {
                if let Some(run) = runs.get(current) {
                    self.open_run_detail(&run.id);
                }
            }
            KeyCode::Char('r') => {
                if let Some(run) = runs.get(current) {
                    self.open_run_detail(&run.id);
                    self.work.run_focus = RunPane::Receipts;
                    self.focus = Focus::Receipts;
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_models(&mut self, key: KeyEvent) {
        let count = self
            .work
            .models
            .as_ref()
            .map(|view| view.choices.len())
            .unwrap_or(0);
        let current = self.work.models_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down if count > 0 => {
                self.work.models_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.models_selected = current.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End if count > 0 => {
                self.work.models_selected = count - 1;
            }
            KeyCode::Char('G') | KeyCode::Home => self.work.models_selected = 0,
            KeyCode::PageDown if count > 0 => {
                self.work.models_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.models_selected = current.saturating_sub(5),
            KeyCode::Enter | KeyCode::Char('p') => self.dispatch_model_select(),
            KeyCode::Char('s') => self.select_model_for_next_run(),
            KeyCode::Char('r') => {
                self.refresh_models();
                self.set_notice("provider metadata reloaded from the router records");
            }
            KeyCode::Tab => self.switch_settings_tab(3),
            KeyCode::Char(digit @ '1'..='5') => {
                self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
            }
            _ => {}
        }
    }

    pub(super) fn key_history(&mut self, key: KeyEvent) {
        let chats = self.history_chats();
        let count = chats.len();
        let current = self.work.history_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => {
                if self.work.history_filter.is_empty() {
                    self.return_from_sub_screen();
                } else {
                    self.work.history_filter.clear();
                    self.work.history_selected = 0;
                }
            }
            KeyCode::Down if count > 0 => {
                self.work.history_selected = (current + 1).min(count - 1);
            }
            KeyCode::Up => {
                self.work.history_selected = current.saturating_sub(1);
            }
            KeyCode::Char('j') if self.work.history_filter.is_empty() && count > 0 => {
                self.work.history_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') if self.work.history_filter.is_empty() => {
                self.work.history_selected = current.saturating_sub(1);
            }
            KeyCode::End if count > 0 => self.work.history_selected = count - 1,
            KeyCode::Home => self.work.history_selected = 0,
            KeyCode::Char('g') if self.work.history_filter.is_empty() && count > 0 => {
                self.work.history_selected = count - 1;
            }
            KeyCode::Char('G') if self.work.history_filter.is_empty() => {
                self.work.history_selected = 0;
            }
            KeyCode::PageDown if count > 0 => {
                self.work.history_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.history_selected = current.saturating_sub(5),
            KeyCode::Enter => {
                if let Some(chat) = chats.get(current) {
                    let chat_id = chat.id.clone();
                    self.open_chat(&chat_id);
                }
            }
            KeyCode::Backspace => {
                self.work.history_filter.pop();
                self.work.history_selected = 0;
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL)
                    && !key.modifiers.contains(crossterm::event::KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                self.work.history_filter.push(ch);
                self.work.history_selected = 0;
            }
            _ => {}
        }
    }

    pub(super) fn key_search(&mut self, key: KeyEvent) {
        let count = self.work.search_result.flat().len();
        let current = self.work.search_selected.min(count.saturating_sub(1));
        match key.code {
            KeyCode::Esc => {
                if self.work.search_query.is_empty() {
                    self.return_from_sub_screen();
                } else {
                    self.work.search_query.clear();
                    self.work.search_selected = 0;
                    self.refresh_search();
                }
            }
            KeyCode::Down if count > 0 => {
                self.work.search_selected = (current + 1).min(count - 1);
            }
            KeyCode::Up => {
                self.work.search_selected = current.saturating_sub(1);
            }
            KeyCode::Char('j') if self.work.search_query.is_empty() && count > 0 => {
                self.work.search_selected = (current + 1).min(count - 1);
            }
            KeyCode::Char('k') if self.work.search_query.is_empty() => {
                self.work.search_selected = current.saturating_sub(1);
            }
            KeyCode::End if count > 0 => self.work.search_selected = count - 1,
            KeyCode::Home => self.work.search_selected = 0,
            KeyCode::Char('g') if self.work.search_query.is_empty() && count > 0 => {
                self.work.search_selected = count - 1;
            }
            KeyCode::Char('G') if self.work.search_query.is_empty() => {
                self.work.search_selected = 0;
            }
            KeyCode::PageDown if count > 0 => {
                self.work.search_selected = (current + 5).min(count - 1);
            }
            KeyCode::PageUp => self.work.search_selected = current.saturating_sub(5),
            KeyCode::Enter => self.activate_search(),
            KeyCode::Backspace => {
                self.work.search_query.pop();
                self.work.search_selected = 0;
                self.refresh_search();
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL)
                    && !key.modifiers.contains(crossterm::event::KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                self.work.search_query.push(ch);
                self.work.search_selected = 0;
                self.refresh_search();
            }
            _ => {}
        }
    }

    fn review_run_approval(&mut self, run: Option<&RunSummary>) {
        let Some(run) = run else {
            return;
        };
        let pending = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.state == "pending" && approval.run_id == run.id)
            .map(|approval| approval.id.clone());
        if let Some(id) = pending {
            self.open_approval_record(&id);
        } else {
            self.set_notice("no pending approval for this run");
        }
    }

    fn current_runs(&self) -> Vec<RunSummary> {
        if let Some(chat) = self.current_chat() {
            return runs_in_chat(&chat, &self.runs)
                .into_iter()
                .cloned()
                .collect();
        }
        self.current_run.clone().into_iter().collect()
    }
}
