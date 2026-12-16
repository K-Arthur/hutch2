use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{App, Focus, Overlay, Screen, SetupMode};
use crate::events::InputEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    MainChat,
    Start,
    FirstRun,
    ActivityRules,
    SpendOverlay,
    RunDetail,
    CodingDiff,
    StartDaemon,
    CycleTheme,
    Help,
    Quit,
    Assistants,
    AllBots,
    Runs,
    Models,
    History,
    Search,
    NewChat,
    OpenChat(String),
    OpenBot(String),
    Feed,
    Routines,
    Files,
    Settings,
    Providers,
    Themes,
    Theme(String),
}

mod chat;
mod first_run;
mod navigation_keys;
mod overlay;
mod overlay_nav;
mod palette;
mod screens;
mod t5;

pub use palette::palette_kind;

impl App {
    pub fn handle_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key(key) => {
                if key.kind == KeyEventKind::Release {
                    return;
                }
                self.dirty = true;
                self.on_key(key);
            }
            InputEvent::Paste(text) => {
                self.insert_paste(&text);
                self.dirty = true;
            }
            InputEvent::Resize(_, _) => {
                self.dirty = true;
            }
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if ctrl && matches!(key.code, KeyCode::Char('c' | 'C')) {
            self.handle_quit_key();
            return;
        }
        if ctrl && shift && matches!(key.code, KeyCode::Char('t' | 'T')) {
            self.cycle_theme();
            return;
        }
        self.quit_armed = false;
        if ctrl && matches!(key.code, KeyCode::Char('.')) {
            self.open_spend_overlay();
            return;
        }
        if self.overlay != Overlay::None {
            self.overlay_key(key);
            return;
        }
        if self.global_key(key, ctrl, alt, shift) {
            return;
        }
        match self.screen {
            Screen::Start => self.key_start(key, ctrl, alt, shift),
            Screen::FirstRun => self.key_first_run(key, ctrl, alt, shift),
            Screen::Chat => self.key_chat(key, ctrl, alt, shift),
            Screen::Activity => self.key_activity(key, ctrl, alt),
            Screen::RunDetail => self.key_run_detail(key, ctrl, alt),
            Screen::Coding => self.key_coding(key, ctrl, alt),
            Screen::Assistants => self.key_assistants(key),
            Screen::AllBots => self.key_all_bots(key),
            Screen::Runs => self.key_runs(key),
            Screen::Models => self.key_models(key),
            Screen::History => self.key_history(key),
            Screen::Search => self.key_search(key),
            Screen::Themes => self.key_themes(key, ctrl, alt),
            Screen::Settings => self.key_settings(key, ctrl, alt),
            Screen::Providers => self.key_providers(key, ctrl, alt),
            Screen::Routines => self.key_routines(key, ctrl, alt),
            Screen::Files => self.key_files(key, ctrl, alt),
            Screen::Feed => self.key_feed(key, ctrl, alt),
        }
        self.dirty = true;
    }

    fn global_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) -> bool {
        if ctrl && matches!(key.code, KeyCode::Char('k')) {
            self.overlay = Overlay::Palette {
                filter: String::new(),
                selected: 0,
            };
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('p')) {
            self.open_switcher();
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('n')) {
            self.overlay = Overlay::NewChat { selected: 0 };
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('g')) {
            self.open_go_to();
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('m' | 'M')) {
            self.open_models();
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char(',')) {
            self.open_settings();
            return true;
        }
        if ctrl && shift && matches!(key.code, KeyCode::Char('t' | 'T')) {
            self.cycle_theme();
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('/' | '?')) {
            self.overlay = Overlay::Help;
            self.work.help_scroll = 0;
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('e' | 'E')) {
            if self.screen != Screen::FirstRun {
                self.composer_expanded = !self.composer_expanded;
            }
            return true;
        }
        if ctrl && matches!(key.code, KeyCode::Char('b')) {
            if !matches!(self.screen, Screen::Start | Screen::FirstRun) {
                self.sidebar_visible = !self.sidebar_visible;
            }
            return true;
        }
        let _ = shift;
        self.global_typed_key(key, ctrl, alt)
    }

    fn global_typed_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool) -> bool {
        let composing =
            matches!(self.screen, Screen::Start | Screen::Chat) && self.focus == Focus::Composer;
        if !ctrl && !alt && matches!(key.code, KeyCode::Char('?')) && !composing {
            self.overlay = Overlay::Help;
            self.work.help_scroll = 0;
            return true;
        }
        if !ctrl
            && !alt
            && matches!(key.code, KeyCode::Char('/'))
            && matches!(self.screen, Screen::Start | Screen::Chat)
            && self.focus == Focus::Composer
            && self.composer.is_empty()
        {
            self.overlay = Overlay::Actions { selected: 0 };
            return true;
        }
        false
    }

    fn handle_quit_key(&mut self) {
        if self.active_run().is_some() {
            self.dispatch_cancel();
            self.quit_armed = false;
        } else if self.sending {
            self.set_notice("the run is still starting");
            self.quit_armed = false;
        } else if self.quit_armed {
            self.quit_requested = true;
        } else {
            self.quit_armed = true;
            self.set_notice("Quit armed: press the same key again");
        }
    }

    fn key_start(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        match key.code {
            KeyCode::Esc => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                } else {
                    self.composer.clear();
                }
            }
            KeyCode::Enter => {
                if shift {
                    self.insert_newline();
                } else if self.focus == Focus::StartAction
                    && self
                        .status
                        .as_ref()
                        .is_some_and(|status| status.needs_start())
                {
                    self.dispatch_start_daemon();
                } else if !self.composer.is_empty() {
                    let prompt = self.composer.clone();
                    self.dispatch_send(prompt);
                } else if self.current_run.is_some() || !self.chat_prompt.is_empty() {
                    self.screen = Screen::Chat;
                    self.focus = Focus::Composer;
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                self.insert_char(ch);
            }
            KeyCode::Backspace => {
                self.composer.pop();
            }
            KeyCode::Up => {
                if self.composer.is_empty() {
                    self.recall_history(-1);
                }
            }
            KeyCode::Down => {
                if self.composer.is_empty() {
                    self.recall_history(1);
                }
            }
            KeyCode::Tab if self.focus == Focus::StartAction => {
                self.focus = Focus::Composer;
            }
            _ => {}
        }
    }

    fn key_first_run(&mut self, key: KeyEvent, ctrl: bool, alt: bool, _shift: bool) {
        if ctrl || alt {
            return;
        }
        match self.setup_mode {
            SetupMode::ProviderKey => self.key_setup_provider(key),
            SetupMode::Local => self.key_setup_local(key),
            SetupMode::Workspace => self.key_setup_workspace(key),
            SetupMode::Idle => self.key_setup_idle(key),
        }
    }

    fn recall_history(&mut self, step: isize) {
        if self.history.is_empty() {
            return;
        }
        if step < 0 {
            let next = match self.history_index {
                Some(index) => index.saturating_sub(1),
                None => self.history.len() - 1,
            };
            self.history_index = Some(next);
            self.composer = self.history[next].clone();
        } else if let Some(index) = self.history_index {
            if index + 1 < self.history.len() {
                self.history_index = Some(index + 1);
                self.composer = self.history[index + 1].clone();
            } else {
                self.history_index = None;
                self.composer.clear();
            }
        }
    }

    fn insert_char(&mut self, ch: char) {
        match self.screen {
            Screen::FirstRun => {
                if self.can_rename_bot() || self.can_create_bot() {
                    self.rename_input.push(ch);
                } else if matches!(
                    self.setup_mode,
                    SetupMode::ProviderKey | SetupMode::Workspace
                ) {
                    self.setup_input.push(ch);
                } else {
                    let text = self.setup_missing_text();
                    self.set_notice(text);
                }
            }
            Screen::Start | Screen::Chat => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                if self.focus == Focus::Composer {
                    self.composer.push(ch);
                    self.history_index = None;
                }
            }
            Screen::Activity
            | Screen::RunDetail
            | Screen::Coding
            | Screen::Assistants
            | Screen::AllBots
            | Screen::Runs
            | Screen::Models
            | Screen::History
            | Screen::Search
            | Screen::Themes
            | Screen::Settings
            | Screen::Providers
            | Screen::Routines
            | Screen::Files
            | Screen::Feed => {}
        }
    }

    fn insert_newline(&mut self) {
        if self.screen != Screen::FirstRun && self.focus == Focus::Composer {
            self.composer.push('\n');
            self.composer_expanded = true;
            self.history_index = None;
        }
    }

    fn insert_paste(&mut self, text: &str) {
        if self.screen == Screen::FirstRun {
            match self.setup_mode {
                SetupMode::ProviderKey | SetupMode::Workspace => {
                    for ch in text.chars() {
                        if !ch.is_control() {
                            self.setup_input.push(ch);
                        }
                    }
                }
                SetupMode::Idle => {
                    if self.can_rename_bot() || self.can_create_bot() {
                        for ch in text.chars() {
                            if !ch.is_control() {
                                self.rename_input.push(ch);
                            }
                        }
                    }
                }
                SetupMode::Local => {}
            }
            return;
        }
        if self.focus != Focus::Composer {
            return;
        }
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\n' | '\t' => self.insert_newline(),
                ch if !ch.is_control() => self.insert_char(ch),
                _ => {}
            }
        }
    }
}
