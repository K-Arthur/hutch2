//! The append-only C3 transcript store. One JSON record per line, never
//! rewritten; `store_seq` is monotonic and assigned here.

mod approvals;
pub(crate) mod cost;
mod index;
mod join;
mod log;
pub mod payload;
mod projections;
mod read;
mod reads;
mod record;
mod rollup;
mod run_index;
mod settle;
mod spend;
mod validate;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use crate::json::{Json, JsonError};
use crate::policy::projection::ApprovalIndex;

use self::log::RecordLog;
use self::run_index::RunIndex;
use self::spend::SpendIndex;

pub type AppendListener = Arc<dyn Fn(&Json) + Send + Sync>;

pub use crate::versions::{
    C3_LEGACY_SCHEMA_VERSIONS as LEGACY_SCHEMA_VERSIONS, C3_SCHEMA_VERSION as SCHEMA_VERSION,
};
pub use cost::{
    CostInput, NonTokenCostInput, Reconciliation, Total, UnitPrices, money_json, pico_to_usd,
    rounded_usd, stored_input_cost_usd, usd_to_pico,
};
pub use join::{ApprovalJoin, ReceiptJoin, ToolCallJoin};
pub use payload::{CostSummary, Money, Receipt};
pub use projections::{ContextAccounting, RunOrigin, context_accounting_json};
pub use read::{RunDetail, RunView};
pub use record::{Direction, EventType, RecordDraft, Source, SourceKind};
pub use rollup::{Rollup, RollupSet, rollups, run_total};
pub use spend::{
    PROVIDER_GROUPING, ProviderSpend, SpendAggregation, SpendGroup, aggregate_spend,
    derive_provider,
};

#[derive(Debug)]
pub enum StoreError {
    Io { context: String, source: io::Error },
    Json { context: String, source: JsonError },
    Invalid(String),
    DuplicateRunStart(String),
    AlreadyEnded(String),
    UnknownRun(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::Json { context, source } => write!(formatter, "{context}: {source}"),
            Self::Invalid(message) => write!(formatter, "invalid transcript record: {message}"),
            Self::DuplicateRunStart(run_id) => {
                write!(formatter, "run {run_id} has already started")
            }
            Self::AlreadyEnded(run_id) => write!(formatter, "run {run_id} has already ended"),
            Self::UnknownRun(run_id) => write!(formatter, "run {run_id} has not started"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<JsonError> for StoreError {
    fn from(error: JsonError) -> Self {
        Self::Json {
            context: "parse transcript record".to_string(),
            source: error,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalState {
    Interrupted,
    Cancelled,
    Failed,
    Completed,
}

impl TerminalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interrupted => "interrupted",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
            Self::Completed => "completed",
        }
    }

    fn stop_reason(self) -> &'static str {
        match self {
            Self::Interrupted | Self::Failed => "error",
            Self::Cancelled => "cancelled",
            Self::Completed => "end_turn",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TerminalRun {
    pub run_id: String,
    pub state: TerminalState,
    pub detail: String,
    pub ended_at: String,
}

#[derive(Clone, Debug)]
pub struct RunStart {
    pub run_id: String,
    pub session_id: Option<String>,
    pub prompt: String,
    pub bot_id: String,
    pub backend: String,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub turn: u32,
    pub occurred_at: String,
}

pub struct Store {
    path: PathBuf,
    inner: Mutex<Inner>,
    listeners: Mutex<Vec<AppendListener>>,
}

struct Inner {
    file: fs::File,
    seq: u64,
    run_seq: HashMap<String, u32>,
    started: HashSet<String>,
    ended: HashSet<String>,
    totals: HashMap<String, Total>,
    failed: Option<String>,
    approvals: ApprovalIndex,
    scheduler_records: Vec<Json>,
    records: RecordLog,
    run_index: RunIndex,
    spend: SpendIndex,
    read_offset: u64,
    last_sync: Instant,
}

impl Store {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| StoreError::Io {
                context: format!("create {}", parent.display()),
                source,
            })?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|source| StoreError::Io {
                context: format!("open {}", path.display()),
                source,
            })?;
        let text = settle::read_settled(&mut file, &path)?;
        let mut inner = Inner {
            file,
            seq: 0,
            run_seq: HashMap::new(),
            started: HashSet::new(),
            ended: HashSet::new(),
            totals: HashMap::new(),
            failed: None,
            approvals: ApprovalIndex::default(),
            scheduler_records: Vec::new(),
            records: RecordLog::new(),
            run_index: RunIndex::default(),
            spend: SpendIndex::new(),
            read_offset: text.len() as u64,
            last_sync: Instant::now(),
        };
        index::index_text(&mut inner, &text)?;
        Ok(Self {
            path,
            inner: Mutex::new(inner),
            listeners: Mutex::new(Vec::new()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Force all appended records to stable storage. Called at run boundaries
    /// and on clean shutdown; ordinary appends coalesce syncs by interval.
    pub fn sync(&self) -> Result<(), StoreError> {
        let mut inner = self.lock();
        index::sync_locked(&mut inner).map_err(|source| StoreError::Io {
            context: "sync transcript store".to_string(),
            source,
        })
    }

    pub fn append(&self, draft: RecordDraft) -> Result<Json, StoreError> {
        let record = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            index::append_locked(&mut inner, draft)?
        };
        self.notify_append(&record);
        Ok(record)
    }

    pub fn append_unmapped(
        &self,
        run_id: &str,
        source: &str,
        reason: &str,
        raw: Json,
    ) -> Result<Json, StoreError> {
        let record = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            index::append_unmapped_locked(&mut inner, run_id, source, reason, raw)?
        };
        self.notify_append(&record);
        Ok(record)
    }

    pub fn append_session_unmapped(
        &self,
        session_id: &str,
        source: &str,
        reason: &str,
        raw: Json,
    ) -> Result<Json, StoreError> {
        let record = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            index::append_session_unmapped_locked(&mut inner, session_id, source, reason, raw)?
        };
        self.notify_append(&record);
        Ok(record)
    }

    pub fn start_run(&self, start: RunStart) -> Result<Json, StoreError> {
        self.append_run_start(start, None, "supervisor", None)
    }

    pub fn start_run_from(&self, start: RunStart, source: &str) -> Result<Json, StoreError> {
        self.append_run_start(start, None, source, None)
    }

    pub fn start_run_routed(
        &self,
        start: RunStart,
        routing_variant: Option<&str>,
    ) -> Result<Json, StoreError> {
        self.append_run_start(start, routing_variant, "router", None)
    }
    pub fn start_run_with_extras(
        &self,
        start: RunStart,
        source: &str,
        execution_mode: &str,
        persistent: Option<Json>,
    ) -> Result<Json, StoreError> {
        let extras = Some((execution_mode.to_string(), persistent));
        self.append_run_start(start, None, source, extras)
    }
    fn append_run_start(
        &self,
        start: RunStart,
        routing_variant: Option<&str>,
        source: &str,
        extras: Option<(String, Option<Json>)>,
    ) -> Result<Json, StoreError> {
        let mut payload = payload::run_started(&payload::RunStarted {
            prompt: start.prompt,
            bot_id: start.bot_id,
            backend: start.backend,
            provider: start.provider,
            model: start.model,
            routing_chain: start.routing_chain,
            routing_index: start.routing_index,
            routing_variant: routing_variant.map(str::to_string),
            request_id: format!("req-{}", start.run_id),
            turn: start.turn,
        });
        if let Some((mode, persistent)) = extras {
            payload = payload::with_run_started_extras(payload, &mode, persistent);
        }
        let mut draft = RecordDraft::new(
            EventType::RunStarted,
            start.run_id,
            start.occurred_at,
            Source::hutch(source),
            payload,
        );
        draft.session_id = start.session_id;
        self.append(draft)
    }

    pub fn end_run(&self, terminal: &TerminalRun) -> Result<bool, StoreError> {
        let records = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            if inner.ended.contains(&terminal.run_id) {
                return Ok(false);
            }
            if !inner.started.contains(&terminal.run_id) {
                return Err(StoreError::UnknownRun(terminal.run_id.clone()));
            }
            let total = inner
                .totals
                .get(&terminal.run_id)
                .copied()
                .unwrap_or_else(Total::new);
            let reason = format!(
                "supervisor state {}: {}",
                terminal.state.as_str(),
                terminal.detail
            );
            let raw = Json::object(vec![
                ("state", Json::string(terminal.state.as_str())),
                ("detail", Json::string(&terminal.detail)),
                ("ended_at", Json::string(&terminal.ended_at)),
            ]);
            let first = index::append_unmapped_locked(
                &mut inner,
                &terminal.run_id,
                "supervisor",
                &reason,
                raw,
            )?;
            let payload = payload::run_ended(
                terminal.state.stop_reason(),
                "",
                0,
                true,
                &terminal.ended_at,
                CostSummary::from_total(&total),
            );
            let source = Source::hutch(format!("supervisor:{}", terminal.state.as_str()));
            let draft = RecordDraft::new(
                EventType::RunEnded,
                terminal.run_id.clone(),
                terminal.ended_at.clone(),
                source,
                payload,
            );
            let second = index::append_locked(&mut inner, draft)?;
            vec![first, second]
        };
        for record in &records {
            self.notify_append(record);
        }
        Ok(true)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let mut inner = self.lock();
        let _ = index::sync_locked(&mut inner);
    }
}
