use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::events::WorkerCommand;
use crate::model::{
    BotView, CapsView, DaemonStatus, LocalModel, ProviderKeys, RunDetail, RunSummary, SetupView,
    SpendSummary, ToolCallJoin,
};
use crate::theme::{Theme, theme_index, themes};
use crate::transcript::{Item, build_timeline};
use crate::work::WorkState;
use crate::work::preferences;

pub use crate::work::state::Overlay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    FirstRun,
    Chat,
    Activity,
    RunDetail,
    Coding,
    Assistants,
    AllBots,
    Runs,
    Models,
    History,
    Search,
    Themes,
    Settings,
    Providers,
    Routines,
    Files,
    Feed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Composer,
    Stream,
    StartAction,
    ActivityStream,
    RulesList,
    RunSteps,
    Receipts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupMode {
    Idle,
    ProviderKey,
    Local,
    Workspace,
}

pub const SETUP_PROVIDERS: [(&str, &str); 14] = [
    ("openrouter", "OpenRouter"),
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("google", "Google Gemini"),
    ("xai", "xAI"),
    ("mistral", "Mistral"),
    ("deepseek", "DeepSeek"),
    ("groq", "Groq"),
    ("together", "Together AI"),
    ("fireworks", "Fireworks AI"),
    ("cerebras", "Cerebras"),
    ("moonshot", "Moonshot AI (Kimi)"),
    ("opencode-go", "OpenCode Go"),
    ("commandcode", "Command Code"),
];

pub const SETUP_LOCALS: [(&str, &str); 2] = [("ollama", "Ollama"), ("lmstudio", "LM Studio")];

pub struct App {
    pub screen: Screen,
    pub channel_connected: bool,
    pub channel_error: Option<String>,
    pub status: Option<DaemonStatus>,
    pub main_bot: Option<BotView>,
    pub bots: Vec<BotView>,
    pub bots_error: Option<String>,
    pub providers: Option<ProviderKeys>,
    pub providers_error: Option<String>,
    pub caps: Option<CapsView>,
    pub runs: Vec<RunSummary>,
    pub current_run: Option<RunSummary>,
    pub detail: Option<RunDetail>,
    pub records: Vec<Value>,
    pub tool_calls: Vec<ToolCallJoin>,
    pub chat_prompt: String,
    pub spend: Option<SpendSummary>,
    pub spend_error: Option<String>,
    pub composer: String,
    pub composer_expanded: bool,
    pub queue: Option<String>,
    pub sending: bool,
    pub awaiting_run: Option<String>,
    pub cancel_requested: bool,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub rename_input: String,
    pub setup: Option<SetupView>,
    pub setup_error: Option<String>,
    pub setup_mode: SetupMode,
    pub setup_input: String,
    pub setup_provider_index: usize,
    pub setup_local_index: usize,
    pub setup_local_models: Vec<LocalModel>,
    pub focus: Focus,
    pub stream_focus: Option<usize>,
    pub collapsed: HashSet<usize>,
    pub sidebar_visible: bool,
    pub themes: Vec<Theme>,
    pub theme_index: usize,
    pub unicode: bool,
    pub color: bool,
    pub notice: Option<String>,
    pub overlay: Overlay,
    pub daemon_starting: bool,
    pub quit_armed: bool,
    pub quit_requested: bool,
    pub dirty: bool,
    pub stream_error: Option<String>,
    pub worker_tx: Option<Sender<WorkerCommand>>,
    pub work: WorkState,
    pub app_data: PathBuf,
    pub active_chat_id: String,
    pub active_bot_id: String,
}

impl App {
    pub fn new(unicode: bool) -> Self {
        Self {
            screen: Screen::Start,
            channel_connected: false,
            channel_error: None,
            status: None,
            main_bot: None,
            bots: Vec::new(),
            bots_error: None,
            providers: None,
            providers_error: None,
            caps: None,
            runs: Vec::new(),
            current_run: None,
            detail: None,
            records: Vec::new(),
            tool_calls: Vec::new(),
            chat_prompt: String::new(),
            spend: None,
            spend_error: None,
            composer: String::new(),
            composer_expanded: false,
            queue: None,
            sending: false,
            awaiting_run: None,
            cancel_requested: false,
            history: Vec::new(),
            history_index: None,
            rename_input: String::new(),
            setup: None,
            setup_error: None,
            setup_mode: SetupMode::Idle,
            setup_input: String::new(),
            setup_provider_index: 0,
            setup_local_index: 0,
            setup_local_models: Vec::new(),
            focus: Focus::Composer,
            stream_focus: None,
            collapsed: HashSet::new(),
            sidebar_visible: true,
            themes: themes(),
            theme_index: 0,
            unicode,
            color: true,
            notice: None,
            overlay: Overlay::None,
            daemon_starting: false,
            quit_armed: false,
            quit_requested: false,
            dirty: true,
            stream_error: None,
            worker_tx: None,
            work: WorkState::default(),
            app_data: PathBuf::new(),
            active_chat_id: "main".to_string(),
            active_bot_id: "default".to_string(),
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.themes[self.theme_index.min(self.themes.len().saturating_sub(1))]
    }

    pub fn set_color(&mut self, color: bool) {
        self.color = color;
        self.dirty = true;
    }

    pub fn apply_theme(&mut self, index: usize, persist: bool) {
        if self.themes.is_empty() {
            return;
        }
        let index = index.min(self.themes.len() - 1);
        self.theme_index = index;
        self.work.themes_selected = index;
        let name = self.theme().name.to_string();
        if persist && !self.app_data.as_os_str().is_empty() {
            match preferences::save_theme(&self.app_data, &name) {
                Ok(()) => self.notice = Some(format!("Theme: {name}")),
                Err(error) => {
                    self.notice = Some(format!("Theme: {name} · could not save: {error}"))
                }
            }
        } else {
            self.notice = Some(format!("Theme: {name}"));
        }
        self.dirty = true;
    }

    pub fn apply_theme_by_name(&mut self, name: &str) {
        match theme_index(name) {
            Some(index) => self.apply_theme(index, true),
            None => self.set_notice(format!("unknown theme: {name}")),
        }
    }

    pub fn cycle_theme(&mut self) {
        if self.themes.is_empty() {
            return;
        }
        self.apply_theme((self.theme_index + 1) % self.themes.len(), true);
    }

    pub fn load_theme_preference(&mut self) {
        match preferences::load_theme(&self.app_data) {
            Ok(Some(name)) => match theme_index(&name) {
                Some(index) => {
                    self.theme_index = index;
                    self.work.themes_selected = index;
                }
                None => self.notice = Some(format!("unknown theme preference: {name}")),
            },
            Ok(None) => {}
            Err(error) => self.notice = Some(format!("theme preference unavailable: {error}")),
        }
    }

    pub fn set_notice(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
        self.dirty = true;
    }

    pub fn bot_name(&self) -> String {
        self.main_bot
            .as_ref()
            .map(|bot| bot.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Hutch".to_string())
    }

    pub fn active_run(&self) -> Option<&RunSummary> {
        self.current_run.as_ref().filter(|run| !run.terminal)
    }

    pub fn is_configured(&self) -> bool {
        self.main_bot
            .as_ref()
            .and_then(|bot| bot.model.as_ref())
            .is_some()
    }

    pub fn can_rename_bot(&self) -> bool {
        self.main_bot.as_ref().is_some_and(|bot| bot.configured)
    }

    pub fn workspace_label(&self) -> String {
        self.main_bot
            .as_ref()
            .and_then(|bot| bot.workspace.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "not set".to_string())
    }

    pub fn model_label(&self) -> String {
        self.main_bot
            .as_ref()
            .and_then(|bot| bot.model.as_ref())
            .and_then(|model| model.model.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "not configured".to_string())
    }

    pub fn provider_label(&self) -> String {
        if let Some(provider) = self
            .main_bot
            .as_ref()
            .and_then(|bot| bot.model.as_ref())
            .and_then(|model| model.provider.clone())
            .filter(|value| !value.trim().is_empty())
        {
            return provider;
        }
        if let Some(provider) = self
            .providers
            .as_ref()
            .and_then(|keys| keys.records.first())
            .map(|record| record.provider.clone())
            .filter(|value| !value.trim().is_empty())
        {
            return provider;
        }
        "not configured".to_string()
    }

    pub fn spend_label(&self) -> String {
        match &self.spend {
            Some(spend) => spend.label(),
            None => "today unknown".to_string(),
        }
    }

    pub fn timeline(&self) -> Vec<Item> {
        if self.current_run.is_none() && self.chat_prompt.is_empty() {
            return Vec::new();
        }
        let state = self
            .current_run
            .as_ref()
            .map(|run| run.state.as_str())
            .unwrap_or(if self.sending {
                "starting"
            } else {
                "completed"
            });
        let pending = self
            .current_run
            .as_ref()
            .and_then(|run| run.pending_approval_id.as_deref());
        let created_at = self
            .current_run
            .as_ref()
            .map(|run| run.created_at.as_str())
            .unwrap_or("");
        let mut items = build_timeline(
            &self.chat_prompt,
            &self.records,
            &self.tool_calls,
            state,
            pending,
            created_at,
        );
        self.augment_timeline(&mut items);
        items
    }

    pub fn choose_initial_screen(&mut self) {
        self.focus = Focus::Composer;
        if self.channel_connected && !self.first_run_complete() {
            self.screen = Screen::FirstRun;
        } else {
            self.screen = Screen::Start;
        }
        if self.screen == Screen::Start
            && self
                .status
                .as_ref()
                .is_some_and(|status| status.needs_start())
        {
            self.focus = Focus::StartAction;
        }
        self.dirty = true;
    }
}

mod actions;
mod models_nav;
mod navigation;
mod search_nav;
mod setup;
mod switcher;
mod t5;
mod t5_events;
mod t5_feed;
mod t5_settings;
mod update;
mod work;

pub use switcher::SwitcherEntry;
