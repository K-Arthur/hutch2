//! Settings · Computer use (Figma screen 63, and stop from 65): opening it
//! reads the checks, the browsers open now and the first agent's access;
//! `k` checks again, `a` shows the next agent, space turns that agent's
//! browser on or off, `n` adds an allowed site and `s` stops the first
//! browser open now.

use crossterm::event::{KeyCode, KeyEvent};
use serde_json::Value;

use crate::api_work::change_key;
use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::Problem;

#[derive(Clone, Copy, Debug)]
pub enum ComputerPart {
    Diagnostics,
    Sessions,
    Access,
}

/// How long a running check waits before it is read again.
const RECHECK_MS: u64 = 3_000;

fn still_checking(diagnostics: &Value) -> bool {
    diagnostics
        .get("rows")
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row.get("state").and_then(Value::as_str) == Some("checking"))
        })
}

impl App {
    /// When the screen should read the checks again, while one is running.
    pub(crate) fn computer_recheck_due_ms(&self) -> Option<u64> {
        if self.screen != Screen::Computer {
            return None;
        }
        self.work
            .computer
            .checking_since_ms
            .map(|since| since.saturating_add(RECHECK_MS))
    }

    pub(crate) fn computer_recheck(&mut self, now_ms: u64) {
        if self
            .computer_recheck_due_ms()
            .is_some_and(|due| now_ms >= due)
        {
            self.work.computer.checking_since_ms = None;
            self.send(WorkerCommand::RefreshComputer { agent: None });
        }
    }

    /// The configured agents, in the order `a` steps through them.
    fn computer_agents(&self) -> Vec<(String, String)> {
        self.bots
            .iter()
            .filter(|bot| bot.configured)
            .map(|bot| (bot.id.clone(), bot.name.clone()))
            .collect()
    }

    /// The agent whose access is on screen, with its name.
    pub fn computer_agent(&self) -> Option<(String, String)> {
        let agents = self.computer_agents();
        agents
            .get(self.work.computer.agent_index % agents.len().max(1))
            .cloned()
    }

    fn send(&mut self, command: WorkerCommand) {
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(command);
        }
    }

    pub fn open_computer(&mut self) {
        if !matches!(
            self.screen,
            Screen::Settings
                | Screen::Providers
                | Screen::Themes
                | Screen::Models
                | Screen::Computer
        ) {
            self.work.return_screen = self.screen;
        }
        self.screen = Screen::Computer;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.computer.access = None;
        let agent = self.computer_agent().map(|(id, _)| id);
        self.send(WorkerCommand::RefreshComputer { agent });
        self.dirty = true;
    }

    pub(crate) fn apply_computer(&mut self, part: ComputerPart, result: Result<Value, Problem>) {
        let view = &mut self.work.computer;
        match result {
            Ok(value) => {
                match part {
                    ComputerPart::Diagnostics => {
                        view.checking_since_ms =
                            still_checking(&value).then_some(self.motion_time_ms);
                        view.diagnostics = Some(value);
                    }
                    ComputerPart::Sessions => view.sessions = Some(value),
                    ComputerPart::Access => view.access = Some(value),
                }
                view.error = None;
            }
            Err(problem) => view.error = Some(problem.text()),
        }
        self.dirty = true;
    }

    pub(crate) fn picture(&mut self, approval_id: String, result: Result<String, Problem>) {
        match result {
            Ok(path) => self.set_notice(format!("opened the redacted picture: {path}")),
            Err(problem) => self.set_notice(format!(
                "picture unavailable for {approval_id}: {}",
                problem.text()
            )),
        }
    }

    pub(crate) fn apply_computer_changed(&mut self, verb: &str, result: Result<Value, Problem>) {
        match result {
            Ok(body) if body.get("stopped").and_then(Value::as_bool) == Some(false) => {
                self.set_notice("no browser was open; nothing changed");
            }
            Ok(_) => {
                if matches!(self.overlay, Overlay::ComputerSite { .. }) {
                    self.overlay = Overlay::None;
                }
                self.set_notice(format!("done: {verb}"));
            }
            Err(problem) => {
                if let Overlay::ComputerSite { error, .. } = &mut self.overlay {
                    *error = Some(problem.text());
                }
                self.set_notice(format!("could not {verb}: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    fn computer_toggle_browser(&mut self) {
        let Some((id, _)) = self.computer_agent() else {
            self.set_notice("no agents yet; nothing changed");
            return;
        };
        let on = match self.work.computer.access.as_ref() {
            Some(access) if access.get("agent_id").and_then(Value::as_str) == Some(id.as_str()) => {
                access
                    .get("browser")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            }
            _ => {
                self.set_notice("still reading this agent's access; nothing changed");
                return;
            }
        };
        self.send(WorkerCommand::SetBrowser {
            bot_id: id.clone(),
            on: !on,
            key: change_key("computer", &id),
        });
    }

    fn computer_stop_first(&mut self) {
        let first = self
            .work
            .computer
            .sessions
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("bot_id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        match first {
            Some(bot_id) => self.send(WorkerCommand::StopBrowser { bot_id }),
            None => self.set_notice("no browser is open; nothing to stop"),
        }
    }

    /// Reads the shown agent's access once the agents are known.
    pub(crate) fn refresh_computer_access(&mut self) {
        if let Some((id, _)) = self.computer_agent() {
            self.send(WorkerCommand::RefreshComputer { agent: Some(id) });
        }
    }

    fn computer_next_agent(&mut self) {
        let count = self.computer_agents().len();
        if count == 0 {
            return;
        }
        self.work.computer.agent_index = (self.work.computer.agent_index + 1) % count;
        self.work.computer.access = None;
        let agent = self.computer_agent().map(|(id, _)| id);
        self.send(WorkerCommand::RefreshComputer { agent });
    }

    fn computer_add_site(&mut self) {
        let Some((id, _)) = self.computer_agent() else {
            self.set_notice("no agents yet; nothing changed");
            return;
        };
        let loaded = self.work.computer.access.as_ref().is_some_and(|access| {
            access.get("agent_id").and_then(Value::as_str) == Some(id.as_str())
        });
        if !loaded {
            self.set_notice("still reading this agent's access; nothing changed");
            return;
        }
        self.overlay = Overlay::ComputerSite {
            agent: id,
            value: String::new(),
            include_subdomains: false,
            error: None,
        };
        self.dirty = true;
    }

    pub(crate) fn key_computer(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.return_from_sub_screen(),
            KeyCode::Char('k') => self.send(WorkerCommand::ComputerCheckAgain),
            KeyCode::Char('a') => self.computer_next_agent(),
            KeyCode::Char(' ') => self.computer_toggle_browser(),
            KeyCode::Char('n') => self.computer_add_site(),
            KeyCode::Char('s') => self.computer_stop_first(),
            KeyCode::Tab => self.switch_settings_tab(1),
            KeyCode::Char(digit @ '1'..='6') => {
                self.switch_settings_tab(digit.to_digit(10).unwrap_or(1) as usize);
            }
            _ => {}
        }
        self.dirty = true;
    }
}
