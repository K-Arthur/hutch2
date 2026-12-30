use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{App, Focus, Overlay, Screen, SetupMode};
use crate::events::{InputEvent, WorkerCommand};

mod bot_settings;
mod chat;
mod computer_site;
mod creator;
mod creator_plan;
mod editing;
mod engine;
mod feed_editor;
mod first_run;
pub(crate) mod mention;
mod mouse;
mod navigation_keys;
mod overlay;
mod overlay_nav;
mod palette;
mod pickers;
mod private;
mod provider_key;
mod screens;
pub(crate) mod stream_nav;
mod t5;

pub use palette::{PaletteAction, palette_kind};

impl App {
    pub fn handle_input(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key(key) => {
                if key.kind == KeyEventKind::Release {
                    self.handle_voice_key_release(&key);
                    return;
                }
                self.dirty = true;
                self.on_key(key);
            }
            InputEvent::Mouse(mouse) => {
                self.handle_mouse(mouse);
                self.dirty = true;
            }
            InputEvent::Paste(text) => {
                if !self.abc_paste(&text)
                    && !self.paste_feed_editor(&text)
                    && !self.paste_provider_key(&text)
                    && !self.paste_computer_site(&text)
                {
                    self.insert_paste(&text);
                }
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
        if self.handle_voice_key(&key, ctrl, alt, shift) {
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
            if self.screen != Screen::Creator {
                self.stop_creator_stream();
            }
            return;
        }
        match self.screen {
            Screen::Start => self.key_start(key, ctrl, alt, shift),
            Screen::FirstRun => self.key_first_run(key, ctrl, alt, shift),
            Screen::Chat => self.key_chat(key, ctrl, alt, shift),
            Screen::Activity => self.key_activity(key, ctrl, alt),
            Screen::RunDetail => self.key_run_detail(key, ctrl, alt),
            Screen::Coding => self.key_coding(key, ctrl, alt),
            Screen::Assistants => self.key_assistants_or_lifecycle(key),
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
            Screen::Creator => self.key_creator(key, ctrl, alt),
            Screen::Feed => self.key_feed(key, ctrl, alt),
            Screen::PrivateChat => self.key_private(key, ctrl, alt, shift),
            Screen::BotSettings => self.key_bot_settings(key, ctrl, alt),
            Screen::Computer | Screen::ComputerLive => self.key_computer_screen(key),
            Screen::Conversations => self.key_conversations(key),
            Screen::Conversation => self.key_conversation(key, ctrl, alt),
            Screen::BotPackages => self.key_packages(key),
            Screen::AgentInstructions => self.key_agent_editor(key),
        }
        self.dirty = true;
    }

    fn global_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) -> bool {
        if self.global_tab_key(key, ctrl, alt, shift) {
            return true;
        }
        if ctrl && self.global_ctrl_key(key, shift) {
            return true;
        }
        if self.global_view_key(key, ctrl) {
            return true;
        }
        self.global_typed_key(key, ctrl, alt)
    }

    fn global_tab_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) -> bool {
        if matches!(
            self.screen,
            Screen::FirstRun | Screen::PrivateChat | Screen::Conversation
        ) {
            return false;
        }
        if ctrl && alt && matches!(key.code, KeyCode::Char('t' | 'T')) {
            self.reopen_last_closed_tab();
            return true;
        }
        if ctrl && key.code == KeyCode::BackTab {
            self.cycle_chat_tab(false);
            return true;
        }
        match key.code {
            KeyCode::Tab if ctrl && !alt => {
                if shift {
                    self.cycle_chat_tab(false);
                } else {
                    self.cycle_chat_tab(true);
                }
            }
            KeyCode::Down if alt => self.cycle_chat_tab(true),
            KeyCode::Up if alt => self.cycle_chat_tab(false),
            KeyCode::Char(digit @ '1'..='9') if alt && !ctrl => {
                let index = digit.to_digit(10).unwrap_or(1) as usize - 1;
                self.select_chat_tab(index);
            }
            _ => return false,
        }
        true
    }

    fn global_ctrl_key(&mut self, key: KeyEvent, shift: bool) -> bool {
        match key.code {
            KeyCode::Char('k') => {
                self.overlay = Overlay::Palette {
                    filter: String::new(),
                    selected: 0,
                }
            }
            KeyCode::Char('p' | 'P') if shift || matches!(key.code, KeyCode::Char('P')) => {
                self.open_private_chat()
            }
            KeyCode::Char('p') if !shift => self.open_switcher(),
            KeyCode::Char('W') if self.screen == Screen::Chat => self.close_active_tab(),
            KeyCode::Char('w') if shift && self.screen == Screen::Chat => self.close_active_tab(),
            KeyCode::Char('w' | 'W') if self.screen == Screen::PrivateChat => {
                self.close_private_chat()
            }
            KeyCode::Char('n') => self.overlay = Overlay::NewChat { selected: 0 },
            KeyCode::Char('g') => self.open_go_to(),
            KeyCode::Char('a' | 'A') if shift || matches!(key.code, KeyCode::Char('A')) => {
                self.open_posture_switcher()
            }
            KeyCode::Char('m' | 'M') if shift || matches!(key.code, KeyCode::Char('M')) => {
                self.open_model_picker(true)
            }
            KeyCode::Char('m') if !shift => {
                if self.screen == Screen::PrivateChat {
                    self.open_private_model_picker();
                } else {
                    self.open_models();
                }
            }
            KeyCode::Char('u' | 'U') if self.is_chat_composer() => self.clear_composer(),
            KeyCode::Char('w')
                if matches!(self.screen, Screen::Start | Screen::Chat)
                    && self.focus == Focus::Composer =>
            {
                self.delete_prev_word()
            }
            KeyCode::Char(',') => self.open_settings(),
            KeyCode::Char('t' | 'T') if shift => self.cycle_theme(),
            KeyCode::Char('e' | 'E') if shift => self.open_engine_overlay(),
            KeyCode::Char('/' | '?') => {
                self.overlay = Overlay::Help;
                self.work.help_scroll = 0;
            }
            _ => return false,
        }
        true
    }

    fn is_chat_composer(&self) -> bool {
        matches!(
            self.screen,
            Screen::Start | Screen::Chat | Screen::PrivateChat
        ) && self.focus == Focus::Composer
    }

    fn global_view_key(&mut self, key: KeyEvent, ctrl: bool) -> bool {
        if ctrl && matches!(key.code, KeyCode::Char('e' | 'E')) {
            if self.screen != Screen::FirstRun {
                self.toggle_density();
            } else {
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
        false
    }

    pub fn is_typing_text(&self) -> bool {
        match self.screen {
            Screen::Start | Screen::PrivateChat => self.focus == Focus::Composer,
            Screen::Chat => {
                self.focus == Focus::Composer
                    || (self.focus == Focus::Stream && self.work.t6.question_typing_custom)
            }
            Screen::FirstRun => {
                self.setup_mode != SetupMode::Idle || self.can_rename_bot() || self.can_create_bot()
            }
            Screen::History => !self.work.history_filter.is_empty(),
            Screen::Search => !self.work.search_query.is_empty(),
            Screen::Settings => self.work.settings_caps_edit.is_some(),
            Screen::Themes => self.work.t6.themes_filtering,
            Screen::BotSettings => self.work.t6.bot_settings_edit.is_some(),
            _ => self.abc_typing(),
        }
    }

    fn global_typed_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool) -> bool {
        if !ctrl && !alt && matches!(key.code, KeyCode::Char('?')) && !self.is_typing_text() {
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
        if self.screen == Screen::PrivateChat && self.private.active_run().is_some() {
            if let Some(run_id) = self.private.run_id().map(str::to_string)
                && let Some(tx) = &self.worker_tx
            {
                self.private.cancel_requested = true;
                let _ = tx.send(WorkerCommand::CancelRun { run_id });
                self.set_notice("stopping the private run");
            }
            self.quit_armed = false;
            return;
        }
        if self.active_run().is_some() {
            self.dispatch_cancel();
            self.quit_armed = false;
        } else if self.sending {
            self.set_notice("the run is still starting");
            self.quit_armed = false;
        } else if self.quit_armed {
            if (self.work.voice.active || self.work.voice.starting)
                && let Some(tx) = &self.worker_tx
            {
                let _ = tx.send(WorkerCommand::VoiceStop);
            }
            self.quit_requested = true;
        } else {
            self.quit_armed = true;
            self.set_notice("Quit armed: press the same key again");
        }
    }

    fn key_start(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if self.focus == Focus::Composer && self.handle_mention_key(key) {
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        if self.focus == Focus::Composer
            && self.composer.is_empty()
            && !ctrl
            && !alt
            && self.handle_chat_recovery_key(key.code)
        {
            return;
        }
        if self.handle_composer_edit_key(&key, ctrl, alt) {
            return;
        }
        match key.code {
            KeyCode::Enter => self.key_start_enter(shift),
            KeyCode::PageUp => self.scroll_transcript_from_composer(-5, false),
            KeyCode::PageDown => self.scroll_transcript_from_composer(5, false),
            KeyCode::Char(ch) if !ctrl && !alt => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                self.insert_char(ch);
            }
            KeyCode::Backspace => {
                self.composer_backspace();
                self.work.t6.mention_dismissed = false;
            }
            _ => self.key_start_nav(key),
        }
    }

    fn key_start_enter(&mut self, shift: bool) {
        if shift {
            self.insert_newline();
        } else if self.focus == Focus::StartAction
            && self.status.as_ref().is_some_and(|s| s.needs_start())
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

    fn key_start_nav(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc if self.focus == Focus::StartAction => self.focus = Focus::Composer,
            KeyCode::Esc => self.composer_clear(),
            KeyCode::Up if self.composer.is_empty() || self.history_index.is_some() => {
                self.recall_history(-1);
            }
            KeyCode::Down if self.composer.is_empty() || self.history_index.is_some() => {
                self.recall_history(1);
            }
            KeyCode::Tab if self.focus == Focus::StartAction => self.focus = Focus::Composer,
            KeyCode::Tab => {
                let _ = self.try_tab_complete();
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
}
