use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Overlay};

impl App {
    pub(super) fn provider_key_overlay_key(
        &mut self,
        key: KeyEvent,
        provider: String,
        input: String,
        error: Option<String>,
    ) {
        let mut provider = provider;
        let mut input = input;
        let mut error = error;
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                self.set_notice("provider key entry closed; nothing was sent");
                return;
            }
            KeyCode::Tab => {
                provider = self.cycle_provider_key_overlay(&provider);
                error = None;
            }
            KeyCode::BackTab => {
                provider = self.previous_provider_key_overlay(&provider);
                error = None;
            }
            KeyCode::Enter => {
                self.overlay = Overlay::ProviderKey {
                    provider: provider.clone(),
                    input: input.clone(),
                    error,
                };
                self.submit_provider_key(&provider, &input);
                return;
            }
            KeyCode::Backspace => {
                input.pop();
                error = None;
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                if input.chars().count() < 512 {
                    input.push(ch);
                }
                error = None;
            }
            _ => {}
        }
        self.overlay = Overlay::ProviderKey {
            provider,
            input,
            error,
        };
    }

    pub(super) fn paste_provider_key(&mut self, text: &str) -> bool {
        let Overlay::ProviderKey { input, .. } = &mut self.overlay else {
            return false;
        };
        for ch in text.chars().filter(|ch| !ch.is_control()) {
            if input.chars().count() < 512 {
                input.push(ch);
            }
        }
        true
    }

    fn previous_provider_key_overlay(&self, provider: &str) -> String {
        let len = crate::app::SETUP_PROVIDERS.len();
        let index = crate::app::SETUP_PROVIDERS
            .iter()
            .position(|(id, _)| *id == provider)
            .map(|index| (index + len - 1) % len)
            .unwrap_or(0);
        crate::app::SETUP_PROVIDERS[index].0.to_string()
    }
}
