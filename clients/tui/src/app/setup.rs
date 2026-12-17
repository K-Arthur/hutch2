use super::{App, SETUP_LOCALS, SETUP_PROVIDERS, SetupMode};

impl App {
    pub fn provider_connected(&self) -> bool {
        match &self.setup {
            Some(setup) => setup.provider.connected,
            None => self.is_configured(),
        }
    }

    pub fn workspace_set(&self) -> bool {
        if let Some(setup) = &self.setup {
            return setup
                .workspace
                .path
                .as_ref()
                .is_some_and(|path| !path.trim().is_empty());
        }
        self.main_bot
            .as_ref()
            .and_then(|bot| bot.workspace.as_ref())
            .is_some_and(|path| !path.trim().is_empty())
    }

    pub fn can_create_bot(&self) -> bool {
        !self.can_rename_bot() && self.provider_connected() && self.workspace_set()
    }

    pub fn first_run_complete(&self) -> bool {
        match &self.setup {
            Some(setup) => setup.setup_complete,
            None => self.can_rename_bot() && self.is_configured(),
        }
    }

    pub fn setup_provider(&self) -> (&'static str, &'static str) {
        SETUP_PROVIDERS[self.setup_provider_index % SETUP_PROVIDERS.len()]
    }

    pub fn cycle_setup_provider(&mut self) {
        self.setup_provider_index = (self.setup_provider_index + 1) % SETUP_PROVIDERS.len();
    }

    /// Opens the key field on the first plan-key provider, so the two plans
    /// that have no browser sign-in are reachable without cycling from the top.
    pub fn begin_plan_key_setup(&mut self) {
        if let Some(index) = SETUP_PROVIDERS
            .iter()
            .position(|(id, _)| *id == "opencode-go")
        {
            self.setup_provider_index = index;
        }
        self.setup_mode = SetupMode::ProviderKey;
        self.setup_input.clear();
    }

    pub fn setup_local(&self) -> (&'static str, &'static str) {
        SETUP_LOCALS[self.setup_local_index % SETUP_LOCALS.len()]
    }

    pub fn cycle_setup_local(&mut self) {
        self.setup_local_index = (self.setup_local_index + 1) % SETUP_LOCALS.len();
    }

    pub fn setup_missing_text(&self) -> String {
        match (self.provider_connected(), self.workspace_set()) {
            (false, false) => "connect a model and choose a workspace first".to_string(),
            (false, true) => "connect a model first".to_string(),
            (true, false) => "choose a workspace folder first".to_string(),
            (true, true) => "type a name and press enter".to_string(),
        }
    }

    pub fn masked_setup_input(&self) -> String {
        "\u{2022}".repeat(self.setup_input.chars().count().min(48))
    }
}
