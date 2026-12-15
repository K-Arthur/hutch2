use serde_json::Value;

use crate::model::{
    BotView, CapsView, DaemonStatus, Problem, ProviderKeys, RunDetail, RunSummary, SpendSummary,
};

#[derive(Debug, Clone)]
pub enum InputEvent {
    Key(crossterm::event::KeyEvent),
    Paste(String),
    Resize(u16, u16),
}

#[derive(Debug, Clone)]
pub enum WorkerCommand {
    RefreshAll,
    StartDaemon,
    SendPrompt { prompt: String, bot_id: String },
    CancelRun { run_id: String },
    Subscribe { run_id: String, after: u32 },
    RefreshDetail { run_id: String },
    RenameBot { bot_id: String, name: String },
    Stop,
}

pub enum AppEvent {
    Input(InputEvent),
    Status(Result<DaemonStatus, Problem>),
    DefaultBot(Result<BotView, Problem>),
    Bots(Result<Vec<BotView>, Problem>),
    Providers(Result<ProviderKeys, Problem>),
    Caps(Result<CapsView, Problem>),
    Runs(Result<Vec<RunSummary>, Problem>),
    Detail(Result<RunDetail, Problem>),
    Spend(Result<SpendSummary, Problem>),
    DaemonStarted(Result<DaemonStatus, Problem>),
    RunCreated(Result<RunSummary, Problem>),
    RunCancelled(Result<RunSummary, Problem>),
    BotRenamed(Result<BotView, Problem>),
    SseRecord(Value),
    SseState(Value),
    SseError { run_id: String, message: String },
}
