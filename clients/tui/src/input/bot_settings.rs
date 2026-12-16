use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::app::bot_settings::{BOT_SETTINGS_ROWS, RESIDENT_FACES};
use crate::work::{BotFieldEdit, BotFieldKind, Overlay};

impl App {
    pub(super) fn key_bot_settings(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if let Some(edit) = self.work.t6.bot_settings_edit.clone() {
            self.key_bot_field_edit(key, edit);
            return;
        }
        let last = BOT_SETTINGS_ROWS.saturating_sub(1);
        let cur = self.work.t6.bot_settings_selected.min(last);
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.t6.bot_settings_selected = (cur + 1).min(last);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.t6.bot_settings_selected = cur.saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::End => self.work.t6.bot_settings_selected = last,
            KeyCode::Char('G') | KeyCode::Home => self.work.t6.bot_settings_selected = 0,
            KeyCode::Char('f') => self.cycle_bot_face(),
            KeyCode::Char(' ') if cur == 5 => self.toggle_bot_zdr(),
            KeyCode::Char(' ') if cur == 2 => self.cycle_bot_face(),
            KeyCode::Char('d') => self.duplicate_settings_bot(),
            KeyCode::Enter => self.activate_bot_setting(cur),
            _ => {}
        }
    }

    fn key_bot_field_edit(&mut self, key: KeyEvent, mut edit: BotFieldEdit) {
        match key.code {
            KeyCode::Esc => self.work.t6.bot_settings_edit = None,
            KeyCode::Enter => self.submit_bot_field_edit(edit),
            KeyCode::Backspace => {
                edit.value.pop();
                edit.error = None;
                self.work.t6.bot_settings_edit = Some(edit);
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                edit.value.push(ch);
                edit.error = None;
                self.work.t6.bot_settings_edit = Some(edit);
            }
            _ => {}
        }
    }

    fn activate_bot_setting(&mut self, row: usize) {
        match row {
            0 => self.begin_bot_field_edit(BotFieldKind::Name),
            1 => self.begin_bot_field_edit(BotFieldKind::Role),
            2 => self.cycle_bot_face(),
            3 => {
                if let Some(bot) = self.current_settings_bot().cloned() {
                    self.active_bot_id = bot.id;
                }
                self.open_model_picker(false);
            }
            4 => self.open_spend_caps_direct(),
            5 => self.toggle_bot_zdr(),
            6 => self.open_bot_memory(),
            7 => self.open_posture_switcher(),
            8 => self.show_bot_tools_overlay(),
            9 => self.begin_bot_field_edit(BotFieldKind::Workspace),
            10 => self.open_routines(),
            _ => {}
        }
    }

    fn open_spend_caps_direct(&mut self) {
        self.open_spend_overlay();
        self.open_caps_edit(0);
    }

    fn open_bot_memory(&mut self) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        self.refresh_memory();
        let idx = self
            .work
            .memory_docs
            .iter()
            .position(|doc| {
                doc.title
                    .to_ascii_lowercase()
                    .contains(&bot.name.to_ascii_lowercase())
            })
            .unwrap_or(0);
        if self.work.memory_docs.is_empty() {
            self.set_notice(format!("no saved memory entries yet for {}", bot.name));
        } else {
            self.overlay = Overlay::Memory {
                index: idx,
                scroll: 0,
            };
        }
    }

    fn show_bot_tools_overlay(&mut self) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        let mut lines = vec![format!("Allowed tools for {}", bot.name)];
        match bot.tools {
            Some(tools) if !tools.is_empty() => {
                for tool in tools {
                    lines.push(format!("  · {tool}"));
                }
            }
            _ => lines.push("  default policy tools".to_string()),
        }
        lines.push("Pay, sign, delete, and new sends always park for approval.".to_string());
        self.overlay = Overlay::Source {
            title: format!("{} · tools", bot.name),
            lines,
            scroll: 0,
        };
    }

    pub(super) fn new_bot_overlay_key(
        &mut self,
        key: KeyEvent,
        mut name: String,
        mut role: String,
        mut face_index: usize,
        mut field: usize,
        mut error: Option<String>,
    ) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Tab | KeyCode::BackTab => field = (field + 1) % 3,
            KeyCode::Down if field == 2 => {
                face_index = (face_index + 1) % RESIDENT_FACES.len();
            }
            KeyCode::Up if field == 2 => {
                face_index = face_index
                    .checked_sub(1)
                    .unwrap_or(RESIDENT_FACES.len() - 1);
            }
            KeyCode::Char(' ') if field == 2 => {
                face_index = (face_index + 1) % RESIDENT_FACES.len();
            }
            KeyCode::Enter => {
                self.submit_new_bot(name, role, face_index);
                return;
            }
            KeyCode::Backspace => {
                if field == 0 {
                    name.pop();
                } else if field == 1 {
                    role.pop();
                }
                error = None;
            }
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                if field == 0 {
                    name.push(ch);
                } else if field == 1 {
                    role.push(ch);
                }
                error = None;
            }
            _ => {}
        }
        self.overlay = Overlay::NewBot {
            name,
            role,
            face_index,
            field,
            error,
        };
    }
}
