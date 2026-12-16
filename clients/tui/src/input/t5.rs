use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::events::WorkerCommand;
use crate::work::state::CapsEdit;

impl App {
    pub(super) fn key_themes(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if self.work.t6.themes_filtering {
            self.key_themes_filter(key);
            return;
        }
        match key.code {
            KeyCode::Esc => {
                if self.work.t6.themes_filter.is_empty() {
                    self.return_from_sub_screen();
                } else {
                    self.work.t6.themes_filter.clear();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.themes_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.themes_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.themes_move(17),
            KeyCode::Char('G') | KeyCode::Home => self.themes_move(-17),
            KeyCode::PageDown => self.themes_move(6),
            KeyCode::PageUp => self.themes_move(-6),
            KeyCode::Enter | KeyCode::Char('o') => self.themes_commit(),
            KeyCode::Char('/') => {
                self.work.t6.themes_filtering = true;
            }
            KeyCode::Char('r') => {
                self.work.themes_selected = 0;
                self.apply_theme(0, true);
            }
            KeyCode::Tab => self.switch_settings_tab(5),
            KeyCode::Char(digit @ '1'..='5') => {
                self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
            }
            _ => {}
        }
    }

    fn key_themes_filter(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.work.t6.themes_filtering = false;
                self.work.t6.themes_filter.clear();
            }
            KeyCode::Enter => {
                self.work.t6.themes_filtering = false;
                self.work.t6.themes_filter.clear();
                self.themes_commit();
            }
            KeyCode::Down => self.themes_move(1),
            KeyCode::Up => self.themes_move(-1),
            KeyCode::Backspace => {
                self.work.t6.themes_filter.pop();
                self.select_matching_theme();
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                self.work.t6.themes_filter.push(ch);
                self.select_matching_theme();
            }
            _ => {}
        }
    }

    fn select_matching_theme(&mut self) {
        let needle = self.work.t6.themes_filter.to_ascii_lowercase();
        if let Some((index, _)) = self
            .themes
            .iter()
            .enumerate()
            .find(|(_, t)| t.name.to_ascii_lowercase().contains(&needle))
        {
            self.work.themes_selected = index;
        }
    }

    pub(super) fn key_settings(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if let Some(edit) = self.work.settings_caps_edit.clone() {
            self.settings_form_key(key, edit);
            return;
        }
        match key.code {
            KeyCode::Esc => {
                if self.work.settings_batch_pending.take().is_some() {
                    self.set_notice("pending batching change discarded");
                } else {
                    self.return_from_sub_screen();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.settings_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.settings_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.settings_select(usize::MAX),
            KeyCode::Char('G') | KeyCode::Home => self.work.settings_selected = 0,
            KeyCode::Tab => self.switch_settings_tab(2),
            KeyCode::Char('1'..='5') => {
                if let KeyCode::Char(digit) = key.code {
                    self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.settings_activate_row(),
            KeyCode::Char('e') if self.work.settings_selected == 0 => {
                self.settings_start_caps_edit();
            }
            KeyCode::Char('s') => self.settings_save_batch(),
            _ => {}
        }
    }

    fn settings_move(&mut self, delta: isize) {
        let last = self.settings_row_count().saturating_sub(1);
        self.settings_select(if delta < 0 {
            self.work
                .settings_selected
                .saturating_sub(delta.unsigned_abs())
        } else {
            (self.work.settings_selected + delta as usize).min(last)
        });
    }

    fn settings_select(&mut self, index: usize) {
        let last = self.settings_row_count().saturating_sub(1);
        self.work.settings_selected = index.min(last);
    }

    fn settings_activate_row(&mut self) {
        match self.work.settings_selected {
            0 => self.settings_start_caps_edit(),
            1 => self.settings_toggle_batch(),
            2 => self.set_notice(
                "blocked: notifications have no desktop or daemon store in this build",
            ),
            3 => self.set_notice("blocked: sync is not in this build (relay and sync is S4.2)"),
            4 => {
                if self.app_data.as_os_str().is_empty() {
                    self.set_notice("app-data folder is not set");
                } else {
                    self.set_notice(format!("data location: {}", self.app_data.display()));
                }
            }
            5 => self.set_notice(
                "desktop action: export everything runs in the desktop Settings (Tauri); no channel route",
            ),
            6 => self.set_notice(
                "desktop action: delete everything runs in the desktop Settings (Tauri); no channel route",
            ),
            7 => self.toggle_performance_mode(),
            8 => {
                let detected = crate::work::motion::detect_reduced_motion();
                self.set_reduced_motion(detected);
                let word = if detected { "on" } else { "off" };
                self.set_notice(format!(
                    "Reduced motion: {word} · system signal (HUTCH_TUI_REDUCED_MOTION or OS check)"
                ));
            }
            9 => self.set_notice(
                "unavailable: desktop-shared motion has no desktop or daemon store in this build",
            ),
            10 => self.toggle_density(),
            11 => {
                let id = self.main_bot_id();
                self.open_bot_settings(&id);
            }
            12 => self.open_posture_switcher(),
            13 => self.switch_settings_tab(5),
            14 => {
                self.overlay = crate::work::Overlay::Help;
                self.work.help_scroll = 0;
            }
            _ => {}
        }
    }

    fn settings_form_key(&mut self, key: KeyEvent, mut edit: CapsEdit) {
        match key.code {
            KeyCode::Esc => {
                self.work.settings_caps_edit = None;
                return;
            }
            KeyCode::Tab | KeyCode::BackTab => edit.field = (edit.field + 1) % 2,
            KeyCode::Enter => {
                self.settings_submit_caps(edit);
                return;
            }
            KeyCode::Backspace => {
                if edit.field == 0 {
                    edit.per_run.pop();
                } else {
                    edit.per_day.pop();
                }
                edit.error = None;
            }
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && (ch.is_ascii_digit() || ch == '.') =>
            {
                if edit.field == 0 {
                    edit.per_run.push(ch);
                } else {
                    edit.per_day.push(ch);
                }
                edit.error = None;
            }
            _ => {}
        }
        self.work.settings_caps_edit = Some(edit);
    }

    pub(super) fn key_providers(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down => self.providers_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.providers_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.providers_move(20),
            KeyCode::Char('G') | KeyCode::Home => self.providers_move(-20),
            KeyCode::PageDown => self.providers_scroll_by(5),
            KeyCode::PageUp => self.providers_scroll_by(-5),
            KeyCode::Enter | KeyCode::Char('o') => self.provider_detail(),
            KeyCode::Char('r') => {
                self.refresh_providers_view();
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::RefreshProviders);
                }
                self.set_notice("provider metadata reloaded from router and provider records");
            }
            KeyCode::Tab => self.switch_settings_tab(4),
            KeyCode::Char('1'..='5') => {
                if let KeyCode::Char(digit) = key.code {
                    self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
                }
            }
            KeyCode::Char('n') => self.set_notice(
                "desktop action: adding or connecting a provider key runs in the desktop (Tauri + OS keychain)",
            ),
            KeyCode::Char('t') => self.set_notice(
                "desktop action: testing a provider key runs in the desktop (OS keychain); no channel route",
            ),
            KeyCode::Char('z') => self.set_notice(
                "desktop action: ZDR is recorded per provider and changed in the desktop; the terminal is read-only",
            ),
            _ => {}
        }
    }

    pub(super) fn key_routines(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down => self.routines_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.routines_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.routines_move(100),
            KeyCode::Char('G') | KeyCode::Home => self.routines_move(-100),
            KeyCode::PageDown => self.routines_move(5),
            KeyCode::PageUp => self.routines_move(-5),
            KeyCode::Enter | KeyCode::Char('o') => self.open_routine_target(),
            KeyCode::Char('p') | KeyCode::Char(' ') => self.set_notice(
                "read-only: bot records have no pause or enable flag; edit the schedule and triggers in the bot config",
            ),
            KeyCode::Char('n') => self.set_notice(
                "blocked: creating a routine writes bot config, which this screen does not do in this build",
            ),
            _ => {}
        }
    }

    pub(super) fn key_files(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('j') | KeyCode::Down => self.files_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.files_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.files_move(100),
            KeyCode::Char('G') | KeyCode::Home => self.files_move(-100),
            KeyCode::PageDown => self.files_move(5),
            KeyCode::PageUp => self.files_move(-5),
            KeyCode::Enter => self.open_deliverable(),
            KeyCode::Char('x') => self.set_notice(
                "desktop action: export copies the deliverable and its prompt/sources sidecar from the desktop; this terminal writes nothing to your folders",
            ),
            KeyCode::Char('o') | KeyCode::Char('r') => self.set_notice(
                "desktop action: reveal in the file manager is available in the desktop only",
            ),
            _ => {}
        }
    }

    pub(super) fn key_feed(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Esc => {
                if self.work.feed_why_open {
                    self.work.feed_why_open = false;
                } else {
                    self.return_from_sub_screen();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.feed_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.feed_move(-1),
            KeyCode::Char('g') | KeyCode::End => self.feed_move(100),
            KeyCode::Char('G') | KeyCode::Home => self.feed_move(-100),
            KeyCode::PageDown => self.feed_page(5),
            KeyCode::PageUp => self.feed_page(-5),
            KeyCode::Enter | KeyCode::Char('o') => self.feed_activate(),
            KeyCode::Char('i') => {
                if self.feed_selected_card().is_some() {
                    self.work.feed_why_open = true;
                    self.work.feed_why_scroll = 0;
                } else {
                    self.set_notice("no feed card to explain");
                }
            }
            KeyCode::Char('x') => {
                self.work.feed_why_open = false;
                self.work.feed_why_scroll = 0;
            }
            KeyCode::Char('d') => self.feed_discuss(),
            KeyCode::Char('l') => self.feed_unavailable(
                "let's do it",
                "no plan-and-estimate route in this build; nothing was started",
            ),
            KeyCode::Char('e') => self.feed_unavailable(
                "edit instructions",
                "no feed instructions store or channel route in this build",
            ),
            KeyCode::Char('r') => self.feed_unavailable(
                "remind me later",
                "no feed reminder store or channel route in this build",
            ),
            KeyCode::Char('m') => self.feed_unavailable(
                "manage stopped showing",
                "no stopped-showing store or channel route in this build",
            ),
            _ => {}
        }
    }

    fn feed_page(&mut self, delta: isize) {
        if self.work.feed_why_open {
            self.feed_why_scroll_by(delta);
        } else {
            self.feed_move(delta);
        }
    }

    fn open_routine_target(&mut self) {
        let Some(routine) = self.work.routines.get(self.work.routines_selected).cloned() else {
            self.set_notice("no routine selected");
            return;
        };
        if let Some(run_id) = routine.outcome.and_then(|outcome| outcome.run_id) {
            self.open_run_detail(&run_id);
        } else {
            self.open_assistants(Some(&routine.bot_id));
        }
    }
}
