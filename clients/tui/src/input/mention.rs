use std::fs;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Focus, Overlay, Screen};
use crate::model::BotView;

pub const SLASH_COMMANDS: [(&str, &str); 17] = [
    ("/model", "switch or pick model"),
    ("/posture", "permission posture switcher"),
    ("/theme", "cycle colour theme"),
    ("/compact", "toggle compact / full density"),
    ("/private", "start a private unsaved chat"),
    ("/clear", "clear the composer"),
    ("/search", "search chats, bots and memory"),
    ("/bots", "open assistants roster"),
    ("/settings", "open settings"),
    ("/voice", "start or end real-time voice mode"),
    ("/voice talk", "push-to-talk: press to talk, again to send"),
    ("/voice mute", "mute or unmute the microphone"),
    ("/voice interrupt", "interrupt Hutch while it speaks"),
    ("/help", "open keyboard map"),
    ("/export md", "save this chat as Markdown"),
    ("/export json", "save this chat as JSON"),
    ("/skills", "list, enable/disable, inspect or reload skills"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionKind {
    Bot,
    Slash,
}

#[derive(Clone, Debug)]
pub struct MentionState {
    pub kind: MentionKind,
    pub query: String,
    pub bots: Vec<BotView>,
    pub commands: Vec<(&'static str, &'static str)>,
}

impl MentionState {
    pub fn len(&self) -> usize {
        match self.kind {
            MentionKind::Bot => self.bots.len(),
            MentionKind::Slash => self.commands.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl App {
    pub fn active_mention(&self) -> Option<MentionState> {
        if self.work.t6.mention_dismissed
            || self.focus != Focus::Composer
            || !matches!(self.screen, Screen::Chat | Screen::Start)
        {
            return None;
        }
        let cursor = if self.composer_seen_len == self.composer.len() {
            self.composer_cursor_clamped()
        } else {
            self.composer.len()
        };
        let text = &self.composer[..cursor];
        if text.starts_with('/') && !text.contains(' ') && !text.contains('\n') {
            let needle = text.to_ascii_lowercase();
            let commands: Vec<_> = SLASH_COMMANDS
                .iter()
                .copied()
                .filter(|(cmd, desc)| {
                    cmd.starts_with(&needle) || desc.to_ascii_lowercase().contains(&needle[1..])
                })
                .collect();
            return Some(MentionState {
                kind: MentionKind::Slash,
                query: text.to_string(),
                bots: Vec::new(),
                commands,
            });
        }
        if let Some(token) = trailing_at_token(text) {
            let needle = token.to_ascii_lowercase();
            let bots: Vec<_> = self
                .bots
                .iter()
                .filter(|bot| {
                    needle.is_empty()
                        || bot.name.to_ascii_lowercase().contains(&needle)
                        || bot.id.to_ascii_lowercase().contains(&needle)
                })
                .cloned()
                .collect();
            return Some(MentionState {
                kind: MentionKind::Bot,
                query: token.to_string(),
                bots,
                commands: Vec::new(),
            });
        }
        None
    }

    pub(super) fn handle_mention_key(&mut self, key: KeyEvent) -> bool {
        let Some(state) = self.active_mention() else {
            return false;
        };
        let len = state.len();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl {
            return false;
        }
        match key.code {
            KeyCode::Esc => {
                self.work.t6.mention_dismissed = true;
                true
            }
            KeyCode::Down if len > 0 => {
                self.work.t6.mention_selected = (self.work.t6.mention_selected + 1).min(len - 1);
                true
            }
            KeyCode::Up => {
                self.work.t6.mention_selected = self.work.t6.mention_selected.saturating_sub(1);
                true
            }
            KeyCode::Tab => {
                self.accept_mention(&state);
                true
            }
            KeyCode::Enter => match state.kind {
                MentionKind::Slash if !state.commands.is_empty() => {
                    let idx = self.work.t6.mention_selected.min(len - 1);
                    let cmd = state.commands[idx].0;
                    self.execute_slash_command(cmd);
                    true
                }
                MentionKind::Bot if !state.bots.is_empty() => {
                    self.accept_mention(&state);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    pub(super) fn try_tab_complete(&mut self) -> bool {
        if let Some(state) = self.active_mention() {
            return self.accept_mention(&state);
        }
        if self.complete_workspace_file() {
            return true;
        }
        if self.composer.is_empty() && self.screen == Screen::Chat {
            let len = self.with_timeline(|items| items.len());
            if len > 0 {
                self.focus = Focus::Stream;
                self.stream_focus = Some(len - 1);
                return true;
            }
        }
        false
    }

    fn accept_mention(&mut self, state: &MentionState) -> bool {
        if state.is_empty() {
            return false;
        }
        let idx = self.work.t6.mention_selected.min(state.len() - 1);
        match state.kind {
            MentionKind::Slash => {
                self.set_composer(state.commands[idx].0.to_string());
                self.work.t6.mention_selected = 0;
            }
            MentionKind::Bot => {
                let name = state.bots[idx].name.clone();
                let cursor = if self.composer_seen_len == self.composer.len() {
                    self.composer_cursor_clamped()
                } else {
                    self.composer.len()
                };
                if let Some(at_pos) = self.composer[..cursor].rfind('@') {
                    let suffix = self.composer[cursor..].to_string();
                    let mut next = self.composer[..at_pos].to_string();
                    next.push('@');
                    next.push_str(&name);
                    next.push(' ');
                    let new_cursor = next.len();
                    next.push_str(&suffix);
                    self.set_composer(next);
                    self.composer_cursor = new_cursor;
                    self.composer_seen_len = self.composer.len();
                }
                self.work.t6.mention_selected = 0;
            }
        }
        true
    }

    fn complete_workspace_file(&mut self) -> bool {
        let token = self.composer.split_whitespace().last().unwrap_or("");
        if token.len() < 2 || token.starts_with('/') || token.starts_with('@') {
            return false;
        }
        let ws = self.workspace_label();
        let entries = fs::read_dir(&ws).ok();
        let mut matches: Vec<String> = entries
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with(token))
            .collect();
        for deliv in &self.work.deliverables {
            if deliv.name.starts_with(token) {
                matches.push(deliv.name.clone());
            }
        }
        matches.sort();
        matches.dedup();
        let Some(first) = matches.first() else {
            return false;
        };
        let prefix_len = self.composer.len() - token.len();
        self.composer.truncate(prefix_len);
        self.composer.push_str(first);
        self.composer_cursor = self.composer.len();
        self.composer_seen_len = self.composer.len();
        true
    }

    pub fn execute_slash_command(&mut self, cmd: &str) {
        self.composer_clear();
        self.composer_expanded = false;
        self.work.t6.mention_dismissed = false;
        self.work.t6.mention_selected = 0;
        match cmd {
            "/model" => self.open_model_picker(false),
            "/posture" => self.open_posture_switcher(),
            "/theme" => self.cycle_theme(),
            "/compact" => self.toggle_density(),
            "/private" => self.open_private_chat(),
            "/clear" => self.set_notice("composer cleared"),
            "/search" => self.open_search(),
            "/bots" => self.open_assistants(None),
            "/settings" => self.open_settings(),
            "/help" => {
                self.overlay = Overlay::Help;
                self.work.help_scroll = 0;
            }
            other if other == "/voice" || other.starts_with("/voice ") => {
                self.execute_voice_command(other.trim_start_matches("/voice").trim());
            }
            other
                if matches!(
                    other.split_whitespace().next(),
                    Some(
                        "/studio"
                            | "/creator"
                            | "/render"
                            | "/queue"
                            | "/workflow"
                            | "/plan"
                            | "/check"
                            | "/nle"
                            | "/hardno"
                    )
                ) =>
            {
                self.execute_creator_slash(other);
            }
            "/export md" => self.dispatch_export_session("markdown", None),
            "/export json" => self.dispatch_export_session("json", None),
            other if other == "/skills" || other.starts_with("/skills ") => {
                self.execute_skills_slash(other);
            }
            other if other.starts_with("/export") => self.execute_slash_export(other),
            other => self.set_notice(format!("unknown command: {other}")),
        }
    }

    pub fn resolve_send_target(&self, prompt: &str) -> (String, String) {
        let trimmed = prompt.trim();
        if let Some(rest) = trimmed.strip_prefix('@')
            && let Some((token, tail)) = rest.split_once(char::is_whitespace)
            && !tail.trim().is_empty()
            && let Some(bot) = self
                .bots
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(token) || b.id.eq_ignore_ascii_case(token))
        {
            return (bot.id.clone(), tail.trim().to_string());
        }
        let bot_id = if self.active_bot_id.trim().is_empty() {
            self.main_bot_id()
        } else {
            self.active_bot_id.clone()
        };
        (bot_id, trimmed.to_string())
    }

    pub fn open_local_ollama_switch(&mut self) {
        self.refresh_models();
        let has_local = self.work.models.as_ref().is_some_and(|v| {
            v.choices
                .iter()
                .any(|c| c.provider == "ollama" || c.tier == "local")
        });
        if has_local {
            self.overlay = Overlay::ModelPicker {
                filter: "ollama".to_string(),
                selected: 0,
                for_next_run: false,
            };
        } else {
            self.open_models();
            self.set_notice(
                "no local Ollama model in router; configure one in First run or Models",
            );
        }
    }
}

fn trailing_at_token(text: &str) -> Option<&str> {
    let tail = text.rsplit(char::is_whitespace).next().unwrap_or(text);
    tail.strip_prefix('@')
}
