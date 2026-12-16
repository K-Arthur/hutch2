use crate::app::{App, Overlay};
use crate::glyphs::run_word;
use crate::work::chats::{Chat, PRIVATE_LABEL};
use crate::work::run::short_id;

#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherEntry {
    pub group: String,
    pub chat: Chat,
}

impl App {
    pub fn switcher_entries(&self, filter: &str) -> Vec<SwitcherEntry> {
        let needle = filter.trim().to_lowercase();
        let chats = self.chats();
        let mut entries = Vec::new();
        let mut groups: Vec<String> = Vec::new();
        for chat in chats {
            if !needle.is_empty() && !self.switcher_matches(&chat, &needle) {
                continue;
            }
            let group = self.switcher_group(&chat);
            if !groups.contains(&group) {
                groups.push(group.clone());
            }
            entries.push(SwitcherEntry { group, chat });
        }
        let mut ordered = Vec::new();
        for group in groups {
            for entry in entries.iter().filter(|entry| entry.group == group) {
                ordered.push(entry.clone());
            }
        }
        ordered
    }

    fn switcher_group(&self, chat: &Chat) -> String {
        if chat.is_private() {
            return "PRIVATE".to_string();
        }
        self.bot_by_id(&chat.bot_id)
            .map(|bot| bot.name.to_uppercase())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| chat.bot_id.to_uppercase())
    }

    fn switcher_matches(&self, chat: &Chat, needle: &str) -> bool {
        if chat.is_private() {
            return "private chat · not saved open no preview ever".contains(needle);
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
        haystack.contains(needle)
    }

    pub fn chat_state_text(&self, chat: &Chat) -> String {
        let Some(run_id) = chat.run_ids.first() else {
            return "idle".to_string();
        };
        let Some(run) = self.runs.iter().find(|run| &run.id == run_id) else {
            return "idle".to_string();
        };
        if let Some(approval) = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.state == "pending" && &approval.run_id == run_id)
        {
            return format!("waiting on you · approval {}", short_id(&approval.id));
        }
        run_word(&run.state).to_string()
    }

    pub fn choose_switcher(&mut self, selected: usize) {
        let filter = match &self.overlay {
            Overlay::Switcher { filter, .. } => filter.clone(),
            _ => String::new(),
        };
        let entries = self.switcher_entries(&filter);
        let Some(entry) = entries.get(selected).cloned() else {
            return;
        };
        if entry.chat.is_private() {
            self.overlay = Overlay::None;
            self.set_notice(PRIVATE_LABEL);
            return;
        }
        self.open_chat(&entry.chat.id);
    }

    pub fn open_switcher(&mut self) {
        self.overlay = Overlay::Switcher {
            filter: String::new(),
            selected: 0,
        };
        self.refresh_chats();
        self.dirty = true;
    }
}
