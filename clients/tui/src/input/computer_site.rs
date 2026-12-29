use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::api_work::change_key;
use crate::app::{App, Overlay};
use crate::events::WorkerCommand;

impl App {
    pub(super) fn computer_site_overlay_key(
        &mut self,
        key: KeyEvent,
        agent: String,
        mut value: String,
        mut include_subdomains: bool,
        mut error: Option<String>,
    ) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                self.set_notice("adding a site closed; nothing was sent");
                return;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                include_subdomains = !include_subdomains;
                error = None;
            }
            KeyCode::Enter => {
                error = self.submit_computer_site(&agent, &value, include_subdomains);
            }
            KeyCode::Backspace => {
                value.pop();
                error = None;
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                if value.chars().count() < 253 {
                    value.push(ch);
                }
                error = None;
            }
            _ => {}
        }
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::ComputerSite {
                agent,
                value,
                include_subdomains,
                error,
            };
        }
    }

    fn submit_computer_site(
        &mut self,
        agent: &str,
        value: &str,
        include_subdomains: bool,
    ) -> Option<String> {
        let site = value.trim();
        if site.is_empty() {
            return Some("a site cannot be empty".to_string());
        }
        let Some(tx) = &self.worker_tx else {
            return Some("Channel is not connected".to_string());
        };
        let key = change_key("computer-site", agent);
        let _ = tx.send(WorkerCommand::AddComputerSite {
            bot_id: agent.to_string(),
            value: site.to_string(),
            include_subdomains,
            key,
        });
        self.set_notice(format!("adding {site} for {agent}…"));
        None
    }

    pub(super) fn paste_computer_site(&mut self, text: &str) -> bool {
        let Overlay::ComputerSite { value, .. } = &mut self.overlay else {
            return false;
        };
        for ch in text.chars().filter(|ch| !ch.is_control()) {
            if value.chars().count() < 253 {
                value.push(ch);
            }
        }
        true
    }
}
