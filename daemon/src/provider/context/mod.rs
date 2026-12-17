//! Outbound history processing: deterministic layer one collapse and cap, and
//! the threshold condenser (layer two) with per-run summary state.

mod input;
mod layer_one;
mod layer_two;
mod prompt;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::json::{self, Json};

pub use prompt::{CONDENSER_SYSTEM, build_condense_prompt};

pub const DEFAULT_CONDENSE_THRESHOLD_FRACTION: f64 = 0.70;
pub const MAX_TOOL_OUTPUT_BYTES: usize = 4096;
pub const KEEP_RECENT_EXCHANGES: usize = 4;
const MAX_TRACKED_RUNS: usize = 256;

#[derive(Clone, Debug)]
pub struct SummaryBlock {
    pub source_count: usize,
    pub source_hash: String,
    pub summary: String,
}

#[derive(Default)]
pub struct ContextMemory {
    inner: Mutex<BTreeMap<String, Vec<SummaryBlock>>>,
}

impl ContextMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn blocks(&self, run_id: &str) -> Vec<SummaryBlock> {
        lock(&self.inner).get(run_id).cloned().unwrap_or_default()
    }

    pub fn replace_blocks(&self, run_id: &str, blocks: Vec<SummaryBlock>) {
        let mut map = lock(&self.inner);
        if blocks.is_empty() {
            map.remove(run_id);
            return;
        }
        if map.len() >= MAX_TRACKED_RUNS
            && !map.contains_key(run_id)
            && let Some(first) = map.keys().next().cloned()
        {
            map.remove(&first);
        }
        map.insert(run_id.to_string(), blocks);
    }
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
}

pub struct HistoryOutcome {
    pub messages: Vec<Json>,
    pub blocks: Vec<SummaryBlock>,
    pub fired: Option<FiredCondense>,
    pub context_length: u32,
    pub fraction: f64,
    pub threshold_tokens: u64,
    pub original_tokens: u64,
    pub layer_one_tokens: u64,
}

pub fn process_history<F>(
    messages: &[Json],
    blocks: &[SummaryBlock],
    context_length: u32,
    fraction: f64,
    summarize: F,
) -> Result<HistoryOutcome, String>
where
    F: FnOnce(&CondenseInput) -> Result<String, String>,
{
    let layer = layer_one::process(messages);
    let original_tokens = estimate_tokens(messages);
    let layer_one_tokens = estimate_tokens(&layer.messages);
    layer_two::condense(
        layer,
        blocks,
        context_length,
        fraction,
        original_tokens,
        layer_one_tokens,
        summarize,
    )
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
