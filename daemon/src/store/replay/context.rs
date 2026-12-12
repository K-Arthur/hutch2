use std::collections::HashMap;
use std::path::Path;

use crate::json::{self, Json};
use crate::store::cost::UnitPrices;

use super::StoreError;

pub(crate) struct Context {
    pub session_id: String,
    pub backend: String,
    pub bot_id: String,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub approval_timeout_seconds: u64,
    pub endpoint_name: String,
    pub prices: UnitPrices,
    pub expected: Expected,
}

pub(crate) struct Expected {
    pub raw_records: usize,
    pub events: usize,
    pub unmapped: usize,
    pub computed_usd: f64,
    pub model_level_usd: f64,
    pub provider_usd: f64,
    pub run_ends: usize,
    pub tool_calls: usize,
    pub approvals: usize,
    pub receipts: usize,
    pub run_totals: HashMap<String, f64>,
}
pub(super) fn read_context(fixture_dir: &Path) -> Result<Context, StoreError> {
    let path = fixture_dir.join("context.json");
    let text = std::fs::read_to_string(&path).map_err(|source| StoreError::Io {
        context: format!("read {}", path.display()),
        source,
    })?;
    let value = json::parse(&text).map_err(|error| StoreError::Json {
        context: "parse S0.4 context".to_string(),
        source: error,
    })?;
    let endpoint = field(&value, "endpoint")?;
    let pricing = field(endpoint, "pricing")?;
    let expected = field(&value, "expected")?;
    let mut run_totals = HashMap::new();
    for (run_id, total) in object(field(expected, "run_totals")?)? {
        run_totals.insert(run_id.clone(), number(&total)?);
    }
    Ok(Context {
        session_id: string(&value, "session_id")?.to_string(),
        backend: string(&value, "backend")?.to_string(),
        bot_id: string(&value, "bot_id")?.to_string(),
        provider: string(&value, "provider")?.to_string(),
        model: string(&value, "model")?.to_string(),
        routing_chain: array(field(&value, "routing")?, "fallback_chain")?
            .iter()
            .map(|item| item.as_str().unwrap_or_default().to_string())
            .collect(),
        routing_index: u64(field(field(&value, "routing")?, "fallback_index")?)? as u32,
        approval_timeout_seconds: u64(field(&value, "approval_timeout_seconds")?)?,
        endpoint_name: string(endpoint, "name")?.to_string(),
        prices: UnitPrices {
            prompt: number(field(pricing, "prompt")?)?,
            completion: number(field(pricing, "completion")?)?,
            cache_read: number(field(pricing, "cache_read")?)?,
        },
        expected: Expected {
            raw_records: u64(field(expected, "raw_records")?)? as usize,
            events: u64(field(expected, "events")?)? as usize,
            unmapped: u64(field(expected, "unmapped")?)? as usize,
            computed_usd: number(field(expected, "computed_usd")?)?,
            model_level_usd: number(field(expected, "model_level_usd")?)?,
            provider_usd: number(field(expected, "provider_usd")?)?,
            run_ends: u64(field(expected, "run_ends")?)? as usize,
            tool_calls: u64(field(expected, "tool_calls")?)? as usize,
            approvals: u64(field(expected, "approvals")?)? as usize,
            receipts: u64(field(expected, "receipts")?)? as usize,
            run_totals,
        },
    })
}

fn field<'a>(value: &'a Json, key: &str) -> Result<&'a Json, StoreError> {
    value
        .get(key)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 context is missing {key}")))
}

fn object(value: &Json) -> Result<Vec<(String, Json)>, StoreError> {
    value
        .as_object()
        .map(<[(String, Json)]>::to_vec)
        .ok_or_else(|| StoreError::Invalid("S0.4 context field is not an object".to_string()))
}

fn array<'a>(value: &'a Json, key: &str) -> Result<&'a [Json], StoreError> {
    value
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 context is missing {key}")))
}

fn string<'a>(value: &'a Json, key: &str) -> Result<&'a str, StoreError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| StoreError::Invalid(format!("S0.4 context is missing {key}")))
}

fn number(value: &Json) -> Result<f64, StoreError> {
    value
        .as_f64()
        .ok_or_else(|| StoreError::Invalid("S0.4 context field is not a number".to_string()))
}

fn u64(value: &Json) -> Result<u64, StoreError> {
    value
        .as_u64()
        .ok_or_else(|| StoreError::Invalid("S0.4 context field is not an integer".to_string()))
}
