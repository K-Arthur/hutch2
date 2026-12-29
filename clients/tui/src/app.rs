use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::events::WorkerCommand;
use crate::model::{
    BotView, CapsView, DaemonStatus, LocalModel, ProviderKeys, RunDetail, RunSummary, SetupView,
    SpendSummary, ToolCallJoin,
};
use crate::theme::{Theme, themes};
use crate::transcript::Item;

pub(crate) mod card_cache;
pub(crate) mod chat_cache;
pub(crate) mod outgoing;
pub(crate) mod timeline_cache;
use crate::work::WorkState;
use crate::work::motion::DensityPreference;
use crate::work::private::PrivateSession;
use crate::work::tabs::TabState;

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
    Creator,
    Feed,
    PrivateChat,
    BotSettings,
    Conversations,
    Conversation,
    BotPackages,
    AgentInstructions,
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
    pub composer_cursor: usize,
    pub composer_seen_len: usize,
    pub composer_expanded: bool,
    pub queue: Option<String>,
    /// The message the channel last refused, kept so it can be retried.
    pub failed_send: Option<outgoing::FailedSend>,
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
    pub tabs: TabState,
    pub app_data: PathBuf,
    pub active_chat_id: String,
    pub active_bot_id: String,
    pub performance_mode: bool,
    /// Desktop `appearance.screen_reader` resolved for this TUI session:
    /// explicit On/Off wins; Auto follows HUTCH_SCREEN_READER and otherwise Off.
    pub screen_reader_mode: bool,
    /// A provider key is being tested by the daemon. Each test is a real call to the provider.
    pub provider_key_pending: bool,
    pub reduced_motion: bool,
    pub motion_time_ms: u64,
    pub density: DensityPreference,
    pub viewport_width: usize,
    pub viewport_height: usize,
    pub compact_expanded: HashSet<usize>,
    pub approval_attention: HashMap<String, u64>,
    pub deferred_stream: Vec<Value>,
    pub deferred_stream_since: Option<u64>,
    pub private: PrivateSession,
    pub(crate) records_rev: u64,
    pub(crate) details_rev: u64,
    pub(crate) card_cache: RefCell<card_cache::CardCache>,
    pub(crate) chat_cache: RefCell<chat_cache::ChatCache>,
    pub(crate) history_cache: RefCell<crate::ui::history::HistoryCache>,
    pub(crate) timeline_cache: RefCell<timeline_cache::PublicTimelineCache>,
    pub(crate) private_timeline_cache: RefCell<timeline_cache::PrivateTimelineCache>,
}

macro_rules! app_initial_state {
    ($unicode:expr) => {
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
            composer_cursor: 0,
            composer_seen_len: 0,
            composer_expanded: false,
            queue: None,
            failed_send: None,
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
            unicode: $unicode,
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
            tabs: TabState::default(),
            app_data: PathBuf::new(),
            active_chat_id: "main".to_string(),
            active_bot_id: "default".to_string(),
            performance_mode: false,
            screen_reader_mode: false,
            provider_key_pending: false,
            reduced_motion: false,
            motion_time_ms: 0,
            density: DensityPreference::Auto,
            viewport_width: 120,
            viewport_height: 40,
            compact_expanded: HashSet::new(),
            approval_attention: HashMap::new(),
            deferred_stream: Vec::new(),
            deferred_stream_since: None,
            private: PrivateSession::default(),
            records_rev: 0,
            details_rev: 0,
            card_cache: RefCell::new(card_cache::CardCache::default()),
            chat_cache: RefCell::new(chat_cache::ChatCache::default()),
            history_cache: RefCell::new(crate::ui::history::HistoryCache::default()),
            timeline_cache: RefCell::new(timeline_cache::PublicTimelineCache::default()),
            private_timeline_cache: RefCell::new(timeline_cache::PrivateTimelineCache::default()),
        }
    };
}

impl App {
    pub fn new(unicode: bool) -> Self {
        app_initial_state!(unicode)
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
        self.with_timeline(|items| items.to_vec())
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
pub(crate) mod bot_settings;
mod composer;
mod creator;
mod creator_check;
mod creator_plan;
pub(crate) mod engine;
mod export;
mod hook_tokens;
mod models_nav;
mod navigation;
pub(crate) mod pickers;
mod private;
mod provider_setup;
mod routine_edit;
mod routine_files;
mod search_nav;
mod setup;
mod skills;
mod spend_store;
mod switcher;
mod t4_state;
mod t5;
mod t5_events;
mod t5_feed;
mod t5_feed_instructions;
mod t5_settings;
mod tabs;
mod theme_state;
mod update;
mod voice;
mod work;

pub use switcher::SwitcherEntry;
