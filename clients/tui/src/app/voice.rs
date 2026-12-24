use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde_json::Value;

use crate::app::{App, Focus, Screen};
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::voice::VoiceView;

impl App {
    fn open_chat_surface_for_voice(&mut self) {
        if self.screen != Screen::Chat {
            self.open_chat("main");
        }
        if self.screen != Screen::Chat {
            self.screen = Screen::Chat;
            self.active_chat_id = "main".to_string();
            self.focus = Focus::Composer;
        }
    }

    pub fn toggle_voice_mode(&mut self) {
        if self.work.voice.active || self.work.voice.starting {
            let Some(tx) = &self.worker_tx else {
                self.set_notice("Channel is not connected");
                return;
            };
            let _ = tx.send(WorkerCommand::VoiceStop);
            self.work.voice.starting = false;
            self.work.voice.ptt_held = false;
            self.set_notice("stopping voice mode");
            self.dirty = true;
            return;
        }
        let Some(tx) = self.worker_tx.clone() else {
            self.set_notice("Channel is not connected");
            return;
        };
        self.open_chat_surface_for_voice();
        self.work.voice.begin("hands_free");
        self.set_notice("starting voice mode");
        let _ = tx.send(WorkerCommand::VoiceStart {
            session_mode: "hands_free".to_string(),
        });
        self.dirty = true;
    }

    pub fn voice_push_to_talk(&mut self, held: bool) {
        if !held {
            if !self.work.voice.ptt_held {
                return;
            }
            self.work.voice.ptt_held = false;
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(WorkerCommand::VoicePushToTalk { held: false });
            }
            self.dirty = true;
            return;
        }
        if self.work.voice.ptt_held {
            self.voice_push_to_talk(false);
            return;
        }
        let Some(tx) = self.worker_tx.clone() else {
            self.set_notice("Channel is not connected");
            return;
        };
        if !self.work.voice.active && !self.work.voice.starting {
            self.open_chat_surface_for_voice();
            self.work.voice.begin("push_to_talk");
            self.set_notice("starting push-to-talk");
        }
        self.work.voice.ptt_held = true;
        let _ = tx.send(WorkerCommand::VoicePushToTalk { held: true });
        self.dirty = true;
    }

    pub fn toggle_voice_mute(&mut self) {
        if !self.work.voice.active {
            self.set_notice("voice mode is not active");
            return;
        }
        let muted = !self.work.voice.muted;
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::VoiceMute { muted });
        } else {
            self.set_notice("Channel is not connected");
        }
    }

    pub fn voice_interrupt(&mut self) {
        if !self.work.voice.active {
            self.set_notice("voice mode is not active");
            return;
        }
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::VoiceInterrupt);
            self.set_notice("interrupting voice");
        } else {
            self.set_notice("Channel is not connected");
        }
    }

    /// alt+v / alt+m / alt+i are the bindings terminals can deliver. The ctrl+shift and
    /// ctrl+alt chords stay as quiet aliases for terminals that do report them.
    pub fn handle_voice_key(&mut self, key: &KeyEvent, ctrl: bool, alt: bool, shift: bool) -> bool {
        if ctrl && !alt && matches!(key.code, KeyCode::Char(' ')) {
            if key.kind != KeyEventKind::Repeat {
                self.voice_push_to_talk(true);
            }
            return true;
        }
        let KeyCode::Char(letter) = key.code else {
            return false;
        };
        let alone = alt && !ctrl;
        match letter.to_ascii_lowercase() {
            'v' if alone || (ctrl && shift && !alt) => self.toggle_voice_mode(),
            'm' if alone || (ctrl && alt) => self.toggle_voice_mute(),
            'i' if alone || (ctrl && alt) => self.voice_interrupt(),
            _ => return false,
        }
        true
    }

    /// `/voice`, `/voice talk`, `/voice mute`, `/voice interrupt`: the same actions by name,
    /// for terminals that swallow Alt (macOS Terminal without "Option as Meta", some tmux setups).
    pub fn execute_voice_command(&mut self, action: &str) {
        match action {
            "" => self.toggle_voice_mode(),
            "talk" => self.voice_push_to_talk(true),
            "mute" => self.toggle_voice_mute(),
            "interrupt" => self.voice_interrupt(),
            other => self.set_notice(format!("unknown voice command: {other}")),
        }
    }

    pub fn handle_voice_key_release(&mut self, key: &KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl && !alt && matches!(key.code, KeyCode::Char(' ')) {
            self.voice_push_to_talk(false);
        }
    }

    pub(crate) fn apply_voice_started(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(snapshot) => {
                self.open_chat_surface_for_voice();
                let held = self.work.voice.ptt_held;
                self.work.voice.starting = false;
                self.work.voice.active = true;
                self.work.voice.apply_snapshot(&snapshot);
                self.work.voice.ptt_held = held;
                if self.work.voice.session_mode.is_empty() {
                    self.work.voice.session_mode = "hands_free".to_string();
                }
                if self
                    .notice
                    .as_deref()
                    .is_some_and(|notice| notice.starts_with("starting "))
                {
                    self.notice = None;
                }
            }
            Err(problem) => {
                self.open_chat_surface_for_voice();
                self.work.voice.fail(&problem);
                if self
                    .notice
                    .as_deref()
                    .is_some_and(|notice| notice.starts_with("starting "))
                {
                    self.notice = None;
                }
            }
        }
        self.dirty = true;
    }

    pub(crate) fn apply_voice_stopped(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(_) => {
                self.work.voice = VoiceView::default();
                self.set_notice("voice mode stopped");
            }
            Err(problem) => {
                self.work.voice = VoiceView {
                    error: Some(problem.text()),
                    state: "error".to_string(),
                    ..VoiceView::default()
                };
                self.set_notice(format!("voice stop failed: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    pub(crate) fn apply_voice_action(&mut self, result: Result<Value, Problem>) {
        if let Err(problem) = result {
            self.set_notice(format!("voice: {}", problem.text()));
        }
    }

    pub(crate) fn dismiss_voice_error(&mut self) -> bool {
        if self.work.voice.error.is_none() {
            return false;
        }
        if (self.work.voice.active || self.work.voice.starting)
            && let Some(tx) = &self.worker_tx
        {
            let _ = tx.send(WorkerCommand::VoiceStop);
        }
        self.work.voice = VoiceView::default();
        if self
            .notice
            .as_deref()
            .is_some_and(|notice| notice.starts_with("starting "))
        {
            self.notice = None;
        }
        true
    }

    pub(crate) fn apply_voice_event(&mut self, name: &str, data: &Value) {
        let changed = self.work.voice.apply_event(name, data);
        if changed {
            if name == "voice.state" && data.get("state").and_then(Value::as_str) == Some("idle") {
                self.work.voice.active = false;
                self.work.voice.starting = false;
                self.work.voice.ptt_held = false;
            }
            self.dirty = true;
        }
    }
}
