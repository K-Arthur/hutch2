use crate::app::{App, Screen};
use crate::work::chats::{Chat, ChatKind};
use crate::work::preferences;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry {
    pub id: String,
    pub title: String,
    pub active: bool,
}

impl App {
    pub fn load_tabs_preference(&mut self) {
        match preferences::load_open_tabs(&self.app_data) {
            Ok(tabs) => self.tabs.open = tabs,
            Err(error) => self.notice = Some(format!("tabs preference unavailable: {error}")),
        }
    }

    pub fn remember_tab(&mut self, id: &str) {
        let before = self.tabs.open.len();
        self.tabs.remember(id);
        if self.tabs.open.len() != before {
            self.persist_tabs();
        }
    }

    pub fn persist_tabs(&mut self) {
        if self.app_data.as_os_str().is_empty() {
            return;
        }
        if let Err(error) = preferences::save_open_tabs(&self.app_data, &self.tabs.open) {
            self.set_notice(format!("tabs preference not saved: {error}"));
        }
    }

    pub fn tab_entries(&self) -> Vec<TabEntry> {
        let chats = self.public_chats();
        let mut entries = Vec::new();
        for id in &self.tabs.open {
            if let Some(chat) = chats.iter().find(|chat| &chat.id == id) {
                entries.push(tab_entry(chat, &self.active_chat_id));
            }
        }
        if let Some(chat) = chats.iter().find(|chat| chat.id == self.active_chat_id)
            && !entries.iter().any(|entry| entry.id == chat.id)
        {
            entries.push(tab_entry(chat, &self.active_chat_id));
        }
        if self.screen == Screen::Chat
            && self.active_chat_id.starts_with("new:")
            && !entries.iter().any(|entry| entry.id == self.active_chat_id)
        {
            entries.push(TabEntry {
                id: self.active_chat_id.clone(),
                title: "New chat".to_string(),
                active: true,
            });
        }
        entries
    }

    pub fn cycle_chat_tab(&mut self, forward: bool) {
        let entries = self.tab_entries();
        let ids: Vec<String> = if entries.len() > 1 {
            entries.into_iter().map(|entry| entry.id).collect()
        } else {
            self.public_chats()
                .into_iter()
                .map(|chat| chat.id)
                .collect()
        };
        if ids.len() < 2 {
            return;
        }
        let position = ids
            .iter()
            .position(|id| id == &self.active_chat_id)
            .unwrap_or(if forward { ids.len() - 1 } else { 0 });
        let next = if forward {
            (position + 1) % ids.len()
        } else {
            (position + ids.len() - 1) % ids.len()
        };
        let target = ids[next].clone();
        if target != self.active_chat_id {
            self.open_chat(&target);
        }
    }

    pub fn select_chat_tab(&mut self, index: usize) {
        let entries = self.tab_entries();
        let Some(entry) = entries.get(index) else {
            return;
        };
        if entry.id == self.active_chat_id {
            return;
        }
        let id = entry.id.clone();
        if id.starts_with("new:") {
            let bot_id = id.trim_start_matches("new:").to_string();
            self.open_new_chat_with(&bot_id);
        } else {
            self.open_chat(&id);
        }
    }

    pub fn close_active_tab(&mut self) {
        if self.screen != Screen::Chat {
            self.set_notice("open a chat tab to close it");
            return;
        }
        let active = self.active_chat_id.clone();
        if active == "main" {
            self.set_notice("Main chat tab stays pinned");
            return;
        }
        if active.starts_with("new:") {
            self.set_notice("send the draft message or leave it before closing the tab");
            return;
        }
        let next = self.tabs.close(&active, true);
        self.persist_tabs();
        match next {
            Some(next_id)
                if next_id != active && self.chats().iter().any(|chat| chat.id == next_id) =>
            {
                self.open_chat(&next_id);
            }
            _ => self.goto_first_public_chat(),
        }
        self.set_notice(format!("closed chat tab · {active}"));
    }

    fn goto_first_public_chat(&mut self) {
        if let Some(chat) = self.public_chats().into_iter().next() {
            self.open_chat(&chat.id);
            return;
        }
        self.screen = Screen::Start;
        self.focus = crate::app::Focus::Composer;
        self.overlay = crate::app::Overlay::None;
    }

    pub fn reopen_last_closed_tab(&mut self) {
        let available: Vec<String> = self
            .public_chats()
            .into_iter()
            .map(|chat| chat.id)
            .collect();
        let Some(id) = self
            .tabs
            .reopen(|candidate| available.iter().any(|chat| chat == candidate))
        else {
            self.set_notice("no recently closed chat tab to reopen");
            return;
        };
        if self.chat_exists(&id) {
            self.persist_tabs();
            self.open_chat(&id);
        } else {
            self.persist_tabs();
            self.set_notice(format!("closed chat tab is no longer in the store: {id}"));
        }
    }

    fn chat_exists(&self, id: &str) -> bool {
        self.chats()
            .iter()
            .any(|chat| chat.id == id && !chat.is_private())
    }

    pub fn mark_active_tab_seen(&mut self) {
        if self.screen != Screen::Chat {
            return;
        }
        let chat = self.current_chat();
        let latest = chat.as_ref().and_then(|chat| chat.run_ids.first()).cloned();
        if let Some(chat) = chat
            && chat.id == self.active_chat_id
        {
            self.tabs.mark_seen(&chat.id, latest.as_deref());
        }
    }
}

fn tab_entry(chat: &Chat, active_chat_id: &str) -> TabEntry {
    let title = match chat.kind {
        ChatKind::Main => "Main chat".to_string(),
        ChatKind::Job => chat.title.clone(),
        ChatKind::Private => crate::work::chats::PRIVATE_LABEL.to_string(),
    };
    TabEntry {
        id: chat.id.clone(),
        title,
        active: chat.id == active_chat_id,
    }
}
