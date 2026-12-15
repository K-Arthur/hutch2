use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{App, Focus, Overlay, Screen};
use crate::events::InputEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    MainChat,
    Start,
    FirstRun,
    StartDaemon,
    CycleTheme,
    Help,
    Quit,
}

impl App {
    pub fn handle_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key(key) => {
                if key.kind == KeyEventKind::Release {
                    return;
                }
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
        self.quit_armed = false;
        if self.overlay != Overlay::None {
            self.overlay_key(key);
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('k')) {
            self.overlay = Overlay::Palette {
                filter: String::new(),
                selected: 0,
            };
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('p')) {
            self.overlay = Overlay::Switcher { selected: 0 };
            return;
        }
        if ctrl && shift && matches!(key.code, KeyCode::Char('t' | 'T')) {
            self.cycle_theme();
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('/' | '?')) {
            self.overlay = Overlay::Help;
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('e' | 'E')) {
            if self.screen != Screen::FirstRun {
                self.composer_expanded = !self.composer_expanded;
            }
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('b')) {
            if self.screen == Screen::Chat {
                self.sidebar_visible = !self.sidebar_visible;
            }
            return;
        }
        if shift
            && matches!(key.code, KeyCode::Char('?'))
            && self.screen != Screen::FirstRun
            && self.focus != Focus::Composer
        {
            self.overlay = Overlay::Help;
            return;
        }
        match self.screen {
            Screen::Start => self.key_start(key, ctrl, alt, shift),
            Screen::FirstRun => self.key_first_run(key, ctrl, alt, shift),
            Screen::Chat => self.key_chat(key, ctrl, alt, shift),
        }
        self.dirty = true;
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
        match key.code {
            KeyCode::Esc => {
                self.screen = Screen::Start;
                self.focus = if self
                    .status
                    .as_ref()
                    .is_some_and(|status| status.needs_start())
                {
                    Focus::StartAction
                } else {
                    Focus::Composer
                };
            }
            KeyCode::Enter => {
                if self.can_rename_bot() {
                    self.dispatch_rename();
                } else {
                    self.set_notice(
                        "blocked: the main bot is implicit until a configured bot exists",
                    );
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.insert_char(ch),
            KeyCode::Backspace if self.can_rename_bot() => {
                self.rename_input.pop();
            }
            _ => {}
        }
    }

    fn key_chat(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if self.focus == Focus::Stream {
            self.key_stream(key);
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        match key.code {
            KeyCode::Esc => self.handle_esc_chat(),
            KeyCode::Enter => {
                if shift {
                    self.insert_newline();
                } else if !self.composer.is_empty() {
                    let prompt = self.composer.clone();
                    self.dispatch_send(prompt);
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.insert_char(ch),
            KeyCode::Backspace => {
                self.composer.pop();
                self.history_index = None;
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
            KeyCode::Tab => {}
            _ => {}
        }
    }

    fn handle_esc_chat(&mut self) {
        if self.active_run().is_some() {
            self.dispatch_cancel();
            return;
        }
        if self.focus == Focus::Stream {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            return;
        }
        if !self.composer.is_empty() {
            self.composer.clear();
            self.history_index = None;
            return;
        }
        let items = self.timeline();
        if !items.is_empty() {
            self.focus = Focus::Stream;
            self.stream_focus = Some(items.len() - 1);
        }
    }

    fn key_stream(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.handle_esc_chat();
            return;
        }
        let items = self.timeline();
        let len = items.len();
        if len == 0 {
            return;
        }
        let current = self.stream_focus.unwrap_or(len - 1).min(len - 1);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.stream_focus = Some((current + 1).min(len - 1));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.stream_focus = Some(current.saturating_sub(1));
            }
            KeyCode::Char('g') | KeyCode::End => {
                self.stream_focus = Some(len - 1);
            }
            KeyCode::Char('G') | KeyCode::Home => {
                self.stream_focus = Some(0);
            }
            KeyCode::Char('x') | KeyCode::Enter | KeyCode::Char('o') => {
                if self.collapsed.contains(&current) {
                    self.collapsed.remove(&current);
                } else {
                    self.collapsed.insert(current);
                }
            }
            KeyCode::Char('s') => self.dispatch_cancel(),
            KeyCode::Char('r') => self.set_notice("receipts view arrives with T2"),
            KeyCode::Char('d') => self.set_notice("diff view arrives with T2"),
            KeyCode::PageUp => {
                self.stream_focus = Some(current.saturating_sub(5));
            }
            KeyCode::PageDown => {
                self.stream_focus = Some((current + 5).min(len - 1));
            }
            _ => {}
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
                if self.can_rename_bot() {
                    self.rename_input.push(ch);
                } else {
                    self.set_notice(
                        "blocked: the main bot is implicit until a configured bot exists",
                    );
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
            if !self.can_rename_bot() {
                return;
            }
            for ch in text.chars() {
                if !ch.is_control() {
                    self.rename_input.push(ch);
                }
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

mod overlay;
