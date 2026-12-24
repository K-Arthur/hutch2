use crate::app::SETUP_PROVIDERS;
use crate::app::{App, Overlay};

impl App {
    pub fn open_provider_key_overlay(&mut self) {
        let selected = self
            .work
            .providers_view
            .as_ref()
            .and_then(|view| view.providers.get(self.work.providers_selected))
            .map(|provider| provider.id.clone());
        let provider = selected
            .filter(|id| SETUP_PROVIDERS.iter().any(|(known, _)| known == id))
            .unwrap_or_else(|| SETUP_PROVIDERS[0].0.to_string());
        self.overlay = Overlay::ProviderKey {
            provider,
            input: String::new(),
            error: None,
        };
        // Opening the overlay is a deliberate act, so it never stays blocked by
        // a reply that did not arrive.
        self.provider_key_pending = false;
    }

    pub fn cycle_provider_key_overlay(&mut self, provider: &str) -> String {
        let index = SETUP_PROVIDERS
            .iter()
            .position(|(id, _)| *id == provider)
            .map(|index| (index + 1) % SETUP_PROVIDERS.len())
            .unwrap_or(0);
        SETUP_PROVIDERS[index].0.to_string()
    }

    pub fn provider_display_name(&self, provider: &str) -> String {
        SETUP_PROVIDERS
            .iter()
            .find(|(id, _)| *id == provider)
            .map(|(_, name)| (*name).to_string())
            .or_else(|| {
                self.work.providers_view.as_ref().and_then(|view| {
                    view.providers
                        .iter()
                        .find(|item| item.id == provider)
                        .map(|item| item.name.clone())
                })
            })
            .unwrap_or_else(|| provider.to_string())
    }

    pub fn submit_provider_key(&mut self, provider: &str, input: &str) {
        if self.provider_key_pending {
            return;
        }
        let key = input.trim();
        if key.is_empty() {
            if let Overlay::ProviderKey { error, .. } = &mut self.overlay {
                *error = Some("the key cannot be empty".to_string());
            }
            return;
        }
        let Some(tx) = &self.worker_tx else {
            if let Overlay::ProviderKey { error, .. } = &mut self.overlay {
                *error = Some("Channel is not connected".to_string());
            }
            return;
        };
        let _ = tx.send(crate::events::WorkerCommand::ConnectProviderKey {
            provider: provider.to_string(),
            key: key.to_string(),
        });
        self.provider_key_pending = true;
        if let Overlay::ProviderKey { error, .. } = &mut self.overlay {
            *error = Some("connecting and testing the key with the daemon...".to_string());
        }
        self.set_notice(format!("connecting {provider} key"));
    }
}
