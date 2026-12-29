use crate::model::{
    BotView, CapsView, ConnectResult, DaemonStatus, Problem, ProviderKeys, RunDetail, RunSummary,
    SetupView, SpendSummary, WorkspaceResult,
};
use crate::work::approval::ApprovalView;
use crate::work::feed::FeedInstructionsView;
use crate::work::private::PrivateModelView;
use crate::work::rules::StandingRule;
use serde_json::Value;
#[derive(Debug, Clone)]
pub enum InputEvent {
    Key(crossterm::event::KeyEvent),
    Mouse(crossterm::event::MouseEvent),
    Paste(String),
    Resize(u16, u16),
}
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum WorkerCommand {
    RefreshAll,
    RefreshWork,
    RefreshSpend,
    RefreshBrief,
    RefreshDigest,
    RefreshStatus,
    RefreshFeedInstructions,
    SaveFeedInstructions {
        content: String,
        label: Option<String>,
    },
    RestoreFeedInstructions {
        version_id: String,
    },
    RefreshSettings,
    RefreshProviders,
    RefreshRoutines,
    SetRoutineEnabled {
        id: String,
        enabled: bool,
        key: String,
    },
    RunRoutineNow {
        id: String,
        key: String,
    },
    FetchRoutineHistory {
        id: String,
    },
    SaveRoutine {
        id: String,
        create: bool,
        body: Value,
        key: String,
    },
    PreviewRoutine {
        body: Value,
    },
    IssueHookToken {
        bot_id: String,
        path: String,
        key: String,
    },
    RevokeHookToken {
        bot_id: String,
        path: String,
    },
    /// Settings · Computer use: the checks, the browsers open now and, when
    /// given, one agent's access.
    RefreshComputer {
        agent: Option<String>,
    },
    ComputerCheckAgain,
    SetBrowser {
        bot_id: String,
        on: bool,
        key: String,
    },
    AddComputerSite {
        bot_id: String,
        value: String,
        include_subdomains: bool,
        key: String,
    },
    StopBrowser {
        bot_id: String,
    },
    TakeoverBrowser(String),
    HandbackBrowser(String),
    PauseBrowser(String),
    ResumeBrowser(String),
    FetchComputerScreen(String),
    StartDaemon,
    StopDaemon,
    RestartDaemon,
    SendPrompt {
        prompt: String,
        bot_id: String,
        persistent: bool,
    },
    FetchPrivateModel {
        bot_id: String,
        provider: Option<String>,
        model: Option<String>,
    },
    StartPrivateRun {
        prompt: String,
        bot_id: String,
        provider: String,
        model: String,
    },
    TrackPrivateRun {
        run_id: Option<String>,
    },
    CancelRun {
        run_id: String,
    },
    Subscribe {
        run_id: String,
        after: u32,
    },
    RefreshDetail {
        run_id: String,
    },
    FetchRunDetail {
        run_id: String,
    },
    RenameBot {
        bot_id: String,
        name: String,
    },
    ConnectProviderKey {
        provider: String,
        key: String,
    },
    CheckProviderKey {
        provider: String,
    },
    RemoveProviderKey {
        provider: String,
    },
    ProbeLocalModel {
        provider: String,
    },
    ConnectLocalModel {
        provider: String,
        model: String,
    },
    SetWorkspace {
        path: String,
    },
    CreateMainBot {
        name: String,
    },
    RefreshChats,
    UpdateBotModel {
        bot_id: String,
        provider: String,
        model: String,
        persistent: bool,
        key: String,
    },
    DecideApproval {
        approval: ApprovalView,
        decision: String,
        key: String,
    },
    OpenApprovalPicture {
        approval_id: String,
    },
    RevokeRule {
        rule_id: String,
        key: String,
    },
    EditRule {
        rule_id: String,
        patch: Value,
        key: String,
    },
    UpdateCaps {
        caps: Value,
        key: String,
    },
    PatchBot {
        bot_id: String,
        patch: Value,
        key: String,
    },
    CreateBot {
        body: Value,
        key: String,
    },
    ExportSession {
        chat_id: String,
        title: String,
        kind: String,
        run_ids: Vec<String>,
        format: String,
        allow_live_private: bool,
        destination: Option<String>,
        app_data: std::path::PathBuf,
    },
    VoiceStart {
        session_mode: String,
    },
    VoiceStop,
    VoicePushToTalk {
        held: bool,
    },
    VoiceMute {
        muted: bool,
    },
    VoiceInterrupt,
    CreatorRefresh,
    CreatorStreamStart {
        after: u64,
    },
    CreatorStreamStop,
    CreatorCancelJob {
        job_id: String,
    },
    CreatorApproveItem {
        plan_id: String,
        item_id: String,
        state: String,
        slot: String,
    },
    CreatorCancelItem {
        plan_id: String,
        item_id: String,
        state: String,
    },
    CreatorPreflightItem {
        plan_id: String,
        item_id: String,
    },
    CreatorExportItem {
        plan_id: String,
        item_id: String,
    },
    CreatorRunWorkflow {
        template: String,
        campaign: String,
        start: String,
    },
    CreatorPlanRefresh,
    CreatorPlanDecide {
        plan_id: String,
        project_id: String,
        kind: crate::work::creator_flow::PlanDecision,
    },
    CreatorPlanRevise {
        plan_id: String,
        base_plan_hash: String,
        change: Value,
    },
    CreatorDeliveryCheck {
        path: String,
        job_id: String,
    },
    CreatorQcResolve {
        qc_id: String,
        finding_id: String,
        resolution: String,
        synthetic: Option<bool>,
    },
    CreatorNleExport {
        project_id: String,
        plan_id: String,
        qc_id: String,
        formats: Vec<String>,
    },
    CreatorQueueDrafts {
        path: String,
    },
    CreatorHardNo {
        edit: crate::work::creator_flow::HardNoEdit,
    },
    SkillsAction {
        verb: String,
        id: Option<String>,
        path: Option<String>,
    },
    Abc(crate::abc::AbcCommand),
    Stop,
}
#[allow(clippy::large_enum_variant)]
pub enum AppEvent {
    Input(InputEvent),
    FocusGained,
    Status(Result<DaemonStatus, Problem>),
    DefaultBot(Result<BotView, Problem>),
    Bots(Result<Vec<BotView>, Problem>),
    Providers(Result<ProviderKeys, Problem>),
    Caps(Result<CapsView, Problem>),
    Runs(Result<Vec<RunSummary>, Problem>),
    Detail(Result<RunDetail, Problem>),
    RunDetail {
        run_id: String,
        result: Result<RunDetail, Problem>,
    },
    Details(Vec<(String, Result<RunDetail, Problem>)>),
    Approvals(Result<Vec<ApprovalView>, Problem>),
    ApprovalDecided {
        approval_id: String,
        decision: String,
        key: String,
        result: Result<ApprovalView, Problem>,
    },
    ApprovalPicture(String, Result<String, Problem>),
    Rules(Result<Vec<StandingRule>, Problem>),
    RuleChanged {
        rule_id: String,
        result: Result<StandingRule, Problem>,
    },
    CapsUpdated(Result<CapsView, Problem>),
    Spend(Result<SpendSummary, Problem>),
    Brief(Result<Value, Problem>),
    Digest(Result<Value, Problem>),
    RoutineFiles(Result<Vec<crate::work::routines::RoutineFile>, Problem>),
    RoutineChanged {
        id: String,
        verb: String,
        result: Result<Value, Problem>,
    },
    RoutineHistory {
        id: String,
        result: Result<Value, Problem>,
    },
    Hooks(Result<Vec<crate::work::routines::HookView>, Problem>),
    RoutineSaved(Result<Value, Problem>),
    RoutinePreview(Result<Value, Problem>),
    HookTokenIssued(Result<Value, Problem>),
    HookTokenRevoked(Result<Value, Problem>),
    ComputerDiagnostics(Result<Value, Problem>),
    ComputerSessions(Result<Value, Problem>),
    ComputerAccess(Result<Value, Problem>),
    ComputerChanged {
        verb: String,
        result: Result<Value, Problem>,
    },
    ComputerScreen(Result<Value, Problem>),
    FeedInstructions(Result<FeedInstructionsView, Problem>),
    FeedInstructionsSaved(Result<FeedInstructionsView, Problem>),
    FeedInstructionsRestored(Result<FeedInstructionsView, Problem>),
    DaemonStarted(Result<DaemonStatus, Problem>),
    DaemonStopped(Result<DaemonStatus, Problem>),
    DaemonRestarted(Result<DaemonStatus, Problem>),
    RunCreated(Result<RunSummary, Problem>),
    PrivateModel(Result<PrivateModelView, Problem>),
    PrivateRunCreated(Result<RunSummary, Problem>),
    RunCancelled(Result<RunSummary, Problem>),
    BotRenamed(Result<BotView, Problem>),
    BotModelUpdated(Result<BotView, Problem>),
    BotPatched(Result<BotView, Problem>),
    BotCreated(Result<BotView, Problem>),
    Setup(Result<SetupView, Problem>),
    ProviderConnected(Result<ConnectResult, Problem>),
    ProviderKeyChecked {
        provider: String,
        result: Result<Value, Problem>,
    },
    ProviderKeyRemoved {
        provider: String,
        result: Result<Value, Problem>,
    },
    LocalProbed(Result<ConnectResult, Problem>),
    LocalConnected(Result<ConnectResult, Problem>),
    WorkspaceSet(Result<WorkspaceResult, Problem>),
    MainBotCreated(Result<BotView, Problem>),
    Exported {
        format: String,
        result: Result<crate::work::export::ExportedFile, Problem>,
    },
    SseRecord(Value),
    SseState(Value),
    SseError {
        run_id: String,
        message: String,
    },
    VoiceStarted(Result<Value, Problem>),
    VoiceStopped(Result<Value, Problem>),
    VoiceAction(Result<Value, Problem>),
    VoiceEvent {
        name: String,
        data: Value,
    },
    CreatorSnapshot(Result<crate::work::creator::CreatorSnapshot, Problem>),
    CreatorMediaEvent {
        name: String,
        data: Value,
    },
    CreatorAction(Result<String, Problem>),
    CreatorPlanSnapshot(Result<crate::work::creator_flow::PlanSnapshot, Problem>),
    CreatorPlanOutcome(Result<crate::work::creator_flow::PlanOutcome, Problem>),
    SkillsAction {
        verb: String,
        result: Result<Value, Problem>,
    },
    Abc(crate::abc::AbcEvent),
}
