//! Anthropic cache-write measurement record. C3's cost and cache event shapes
//! carry no write fields yet, so this explicit unmapped record carries the
//! measured tokens and the live rate-sheet rate used to price them.

use crate::json::Json;
use crate::provider::types::ProviderKind;
use crate::store::{pico_to_usd, usd_to_pico};
use crate::time::now_rfc3339;

use super::Router;
use super::record::{SuccessInput, served_model};

impl Router {
    pub(super) fn record_cache_write_measurement(
        &self,
        input: &SuccessInput<'_>,
        cost_id: &str,
    ) -> Result<(), String> {
        if input.decision.provider.provider.kind != ProviderKind::Anthropic {
            return Ok(());
        }
        let raw = write_payload(input, cost_id);
        self.store
            .append_unmapped(input.run_id, "hutch:router", "cache write measurement", raw)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn write_payload(input: &SuccessInput<'_>, cost_id: &str) -> Json {
    let tokens = input.answer.cache_write_tokens;
    let rate = input.pricing.cache_write_rate;
    let served = served_model(input.model, &input.answer);
    Json::object(vec![
        ("event", Json::string("cache.write.measurement")),
        ("cost_id", Json::string(cost_id)),
        (
            "provider",
            Json::string(&input.decision.provider.provider.id),
        ),
        ("model", Json::string(&served)),
        (
            "generation_id",
            Json::from(input.answer.generation_id.clone()),
        ),
        (
            "serving_endpoint",
            Json::from(input.answer.serving_endpoint.clone()),
        ),
        ("mechanism", Json::string(input.mechanism.as_str())),
        ("cache_write_state", Json::string(write_state(tokens))),
        ("cache_write_tokens", Json::from(tokens)),
        (
            "cache_write_field",
            Json::from(input.answer.cache_write_source.map(str::to_string)),
        ),
        ("cache_write_rate_per_token", Json::from(rate)),
        ("cache_write_rate_source", rate_source(rate)),
        (
            "unpriced_cache_write_tokens",
            Json::from(unpriced(tokens, rate)),
        ),
        ("cache_write_cost_usd", Json::from(write_cost(tokens, rate))),
        ("recorded_at", Json::string(now_rfc3339())),
    ])
}

fn write_state(tokens: Option<u64>) -> &'static str {
    if tokens.is_some() {
        "measured"
    } else {
        "unavailable"
    }
}

fn unpriced(tokens: Option<u64>, rate: Option<f64>) -> Option<u64> {
    tokens.map(|tokens| if rate.is_some() { 0 } else { tokens })
}

fn write_cost(tokens: Option<u64>, rate: Option<f64>) -> Option<f64> {
    match (tokens, rate) {
        (Some(tokens), Some(rate)) => {
            Some(pico_to_usd(usd_to_pico(rate).saturating_mul(tokens as i64)))
        }
        (Some(0), None) => Some(0.0),
        _ => None,
    }
}

fn rate_source(rate: Option<f64>) -> Json {
    if rate.is_some() {
        Json::string("models.dev rate sheet cost.cache_write")
    } else {
        Json::Null
    }
}
