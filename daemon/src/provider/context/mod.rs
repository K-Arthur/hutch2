//! Outbound history processing: deterministic layer one collapse and cap, and
//! the threshold condenser (layer two) with per-run summary state.

mod input;
mod layer_one;
mod layer_two;
mod prefix;
mod prompt;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::json::{self, Json};

pub use prefix::PrefixDelta;
pub use prompt::{CONDENSER_SYSTEM, build_condense_prompt};
/// One raw input message's SHA-256 paired with the exact processed form sent
/// to the provider. Once recorded for a run, later steps reuse the processed
/// form when the raw message hash still matches, so earlier messages in the
/// outbound request never change. Hashing keeps the remembered raw history to
/// one digest per message instead of retaining whole tool outputs.
#[derive(Clone, Debug)]
pub struct FrozenEntry {
    pub raw_sha256: String,
    pub processed: Json,
}
pub type FrozenPrefix = Vec<FrozenEntry>;

pub const DEFAULT_CONDENSE_THRESHOLD_FRACTION: f64 = 0.70;
pub const MAX_TOOL_OUTPUT_BYTES: usize = 4096;
pub const KEEP_RECENT_EXCHANGES: usize = 4;
/// Hard ceiling for one outbound condense request body, measured with the
/// same deterministic bytes-over-4 token estimate used by layer two.
pub const MAX_CONDENSE_REQUEST_TOKENS: u64 = 4096;
/// Explicit output ceiling requested for a condense call (bounded further by
/// the selected housekeeping model's declared maximum output tokens).
pub const CONDENSE_MAX_OUTPUT_TOKENS: u32 = 512;
const MAX_TRACKED_RUNS: usize = 256;

#[derive(Clone, Debug)]
pub struct SummaryBlock {
    pub source_count: usize,
    pub source_hash: String,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondenseBlockKind {
    Cap,
    Budget,
    Billing,
    Route,
    Provider,
}

impl CondenseBlockKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cap => "condense_cap",
            Self::Budget => "run_budget",
            Self::Billing => "provider_billing",
            Self::Route => "housekeeping_route",
            Self::Provider => "housekeeping_provider",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CondenseBlock {
    pub kind: CondenseBlockKind,
    pub message: String,
}

impl CondenseBlock {
    fn new(kind: CondenseBlockKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn cap(message: impl Into<String>) -> Self {
        Self::new(CondenseBlockKind::Cap, message)
    }

    pub fn budget(message: impl Into<String>) -> Self {
        Self::new(CondenseBlockKind::Budget, message)
    }

    pub fn billing(message: impl Into<String>) -> Self {
        Self::new(CondenseBlockKind::Billing, message)
    }

    pub fn route(message: impl Into<String>) -> Self {
        Self::new(CondenseBlockKind::Route, message)
    }

    pub fn provider(message: impl Into<String>) -> Self {
        Self::new(CondenseBlockKind::Provider, message)
    }
}

pub enum CondenseReply {
    Summary(String),
    Shrink(CondenseBlock),
    Blocked(CondenseBlock),
}

#[derive(Default)]
struct RunContext {
    blocks: Vec<SummaryBlock>,
    blocked: Option<CondenseBlock>,
    frozen: FrozenPrefix,
    prefix: Option<prefix::PrefixSnapshot>,
}

#[derive(Default)]
pub struct ContextMemory {
    inner: Mutex<BTreeMap<String, RunContext>>,
}

impl ContextMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn blocks(&self, run_id: &str) -> Vec<SummaryBlock> {
        lock(&self.inner)
            .get(run_id)
            .map(|state| state.blocks.clone())
            .unwrap_or_default()
    }

    pub fn replace_blocks(&self, run_id: &str, blocks: Vec<SummaryBlock>) {
        let mut map = lock(&self.inner);
        if blocks.is_empty()
            && map.get(run_id).is_none_or(|state| {
                state.blocked.is_none() && state.frozen.is_empty() && state.prefix.is_none()
            })
        {
            map.remove(run_id);
            return;
        }
        let state = entry(&mut map, run_id);
        state.blocks = blocks;
    }

    pub fn frozen(&self, run_id: &str) -> FrozenPrefix {
        lock(&self.inner)
            .get(run_id)
            .map(|state| state.frozen.clone())
            .unwrap_or_default()
    }

    pub fn replace_frozen(&self, run_id: &str, frozen: FrozenPrefix) {
        let mut map = lock(&self.inner);
        let state = entry(&mut map, run_id);
        state.frozen = frozen;
    }

    pub fn check_prefix(
        &self,
        run_id: &str,
        route: &str,
        tools: Option<&Json>,
        messages: &[Json],
        condensed: bool,
        context_limit_shrink: bool,
    ) -> Option<PrefixDelta> {
        let mut map = lock(&self.inner);
        let state = entry(&mut map, run_id);
        let (delta, snapshot) = prefix::compare(
            state.prefix.as_ref(),
            route,
            tools,
            messages,
            condensed,
            context_limit_shrink,
        );
        state.prefix = Some(snapshot);
        delta
    }

    pub fn blocked(&self, run_id: &str) -> Option<CondenseBlock> {
        lock(&self.inner)
            .get(run_id)
            .and_then(|state| state.blocked.clone())
    }

    pub fn mark_blocked(&self, run_id: &str, block: CondenseBlock) {
        let mut map = lock(&self.inner);
        let state = entry(&mut map, run_id);
        state.blocked = Some(block);
    }
}

fn entry<'a>(map: &'a mut BTreeMap<String, RunContext>, run_id: &str) -> &'a mut RunContext {
    if map.len() >= MAX_TRACKED_RUNS
        && !map.contains_key(run_id)
        && let Some(first) = map.keys().next().cloned()
    {
        map.remove(&first);
    }
    map.entry(run_id.to_string()).or_default()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub struct CondenseInput {
    pub goal: String,
    pub approvals: Vec<String>,
    pub source_messages: Vec<Json>,
}

#[derive(Clone, Debug)]
pub struct FiredCondense {
    pub span: usize,
    pub source_count: usize,
    pub source_hash: String,
    pub before_tokens: u64,
    pub after_tokens: u64,
    pub before_bytes: usize,
    pub after_bytes: usize,
    pub chunks: usize,
}

pub struct HistoryOutcome {
    pub messages: Vec<Json>,
    pub blocks: Vec<SummaryBlock>,
    pub fired: Option<FiredCondense>,
    pub blocked: Option<CondenseBlock>,
    pub frozen: FrozenPrefix,
    pub context_limit_shrink: bool,
    pub context_length: u32,
    pub fraction: f64,
    pub threshold_tokens: u64,
    pub original_tokens: u64,
    pub layer_one_tokens: u64,
}

#[allow(clippy::too_many_arguments)]
pub fn process_history<F>(
    messages: &[Json],
    previous_blocks: &[SummaryBlock],
    frozen: &[FrozenEntry],
    context_length: u32,
    fraction: f64,
    allow_condense: bool,
    summarize: F,
) -> Result<HistoryOutcome, String>
where
    F: FnMut(&CondenseInput) -> CondenseReply,
{
    let original_tokens = estimate_tokens(messages);
    let (layer, context_limit_shrink) = layer_one_for_run(messages, frozen, context_length);
    let layer_one_tokens = estimate_tokens(&layer.messages);
    let mut outcome = layer_two::condense(
        layer,
        previous_blocks,
        context_length,
        fraction,
        original_tokens,
        layer_one_tokens,
        allow_condense,
        summarize,
    )?;
    outcome.context_limit_shrink = context_limit_shrink;
    Ok(outcome)
}

/// Layer one normally freezes messages once sent so the provider prefix stays
/// stable. If the frozen history would already reach the model's hard context
/// length, prefix stability is sacrificed to keep the run alive; the caller
/// records this as `context_limit_shrink` with its re-read cost.
fn layer_one_for_run(
    messages: &[Json],
    frozen: &[FrozenEntry],
    context_length: u32,
) -> (layer_one::Processed, bool) {
    let layer = layer_one::process(messages, frozen);
    if frozen.is_empty() || estimate_tokens(&layer.messages) < u64::from(context_length) {
        return (layer, false);
    }
    let fresh = layer_one::process(messages, &[]);
    if estimate_tokens(&fresh.messages) < estimate_tokens(&layer.messages) {
        (fresh, true)
    } else {
        (layer, false)
    }
}

pub fn estimate_tokens(messages: &[Json]) -> u64 {
    let bytes = Json::Array(messages.to_vec()).to_string().len();
    ((bytes as u64).saturating_add(3)) / 4
}

pub fn validate_config(value: Option<&Json>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    if matches!(value, Json::Null) {
        return Ok(());
    }
    let entries = value
        .as_object()
        .ok_or_else(|| "router config: context_management must be an object".to_string())?;
    for (key, _) in entries {
        if key != "condense_threshold_fraction" {
            return Err(format!(
                "router config: context_management has unknown field {key}"
            ));
        }
    }
    if let Some(fraction) = value.get("condense_threshold_fraction") {
        validate_fraction(fraction)?;
    }
    Ok(())
}

pub fn validate_fraction(value: &Json) -> Result<(), String> {
    let fraction = value.as_f64().ok_or_else(|| {
        "router config: context_management.condense_threshold_fraction must be a number".to_string()
    })?;
    if !fraction.is_finite() || fraction <= 0.0 || fraction > 1.0 {
        return Err(
            "router config: context_management.condense_threshold_fraction must be greater than 0 and at most 1"
                .to_string(),
        );
    }
    Ok(())
}

pub fn threshold_fraction(app_data: &Path) -> Result<f64, String> {
    let path = app_data.join("router.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let Some(config) = value.get("context_management") else {
        return Ok(DEFAULT_CONDENSE_THRESHOLD_FRACTION);
    };
    validate_config(Some(config))?;
    match config.get("condense_threshold_fraction") {
        Some(fraction) => fraction
            .as_f64()
            .ok_or_else(|| "router config: condense threshold must be a number".to_string()),
        None => Ok(DEFAULT_CONDENSE_THRESHOLD_FRACTION),
    }
}

pub(super) fn threshold_tokens(context_length: u32, fraction: f64) -> u64 {
    let estimated = (f64::from(context_length) * fraction).floor();
    if estimated.is_finite() && estimated > 0.0 {
        estimated as u64
    } else {
        1
    }
}

pub(super) fn source_hash(messages: &[Json]) -> String {
    let text = Json::Array(messages.to_vec()).to_string();
    crate::sha256::sha256_hex(text.as_bytes())
}

pub(super) fn summary_message(summary: &str) -> Json {
    Json::object(vec![
        ("role", Json::string("user")),
        (
            "content",
            Json::string(format!("[context summary]\n{}", summary.trim())),
        ),
    ])
}
