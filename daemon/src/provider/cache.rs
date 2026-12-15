use crate::json::Json;

use super::pricing::ResolvedPricing;
use super::prompt::{CacheMechanism, PromptAssembly};
use super::request::ProviderAnswer;

#[derive(Clone, Copy, Debug)]
pub struct CacheMeasurement<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub generation_id: Option<&'a str>,
    pub serving_endpoint: Option<&'a str>,
    pub mechanism: CacheMechanism,
    pub assembly: &'a PromptAssembly,
    pub answer: &'a ProviderAnswer,
    pub pricing: ResolvedPricing,
}

impl CacheMeasurement<'_> {
    pub fn read_state(&self) -> &'static str {
        if self.answer.cached_input_tokens.is_some() {
            "measured"
        } else {
            "unavailable"
        }
    }

    pub fn unpriced_cache_tokens(&self) -> Option<u64> {
        self.answer.cached_input_tokens.map(|tokens| {
            if self.pricing.cache_rate.is_some() {
                0
            } else {
                tokens
            }
        })
    }

    pub fn to_json(self) -> Json {
        Json::object(vec![
            ("event", Json::string("cache_measurement")),
            ("provider", Json::string(self.provider)),
            ("model", Json::string(self.model)),
            (
                "generation_id",
                Json::from(self.generation_id.map(str::to_string)),
            ),
            (
                "serving_endpoint",
                Json::from(self.serving_endpoint.map(str::to_string)),
            ),
            ("mechanism", Json::string(self.mechanism.as_str())),
            (
                "prefix_layers",
                Json::Array(
                    self.assembly
                        .stable_layers
                        .iter()
                        .map(|name| Json::string(*name))
                        .collect(),
                ),
            ),
            ("prefix_bytes", Json::from(self.assembly.prefix.len())),
            ("prefix_sha256", Json::string(self.assembly.prefix_sha256())),
            ("cache_read_state", Json::string(self.read_state())),
            (
                "cache_read_tokens",
                Json::from(self.answer.cached_input_tokens),
            ),
            (
                "cache_read_field",
                Json::from(self.answer.cache_read_source.map(str::to_string)),
            ),
            ("cache_rate_per_token", Json::from(self.pricing.cache_rate)),
            (
                "unpriced_cache_tokens",
                Json::from(self.unpriced_cache_tokens()),
            ),
        ])
    }
}
