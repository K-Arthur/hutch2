use crate::json::Json;

use super::super::prompt::CacheMechanism;
use super::super::types::Tier;

#[derive(Clone, Debug)]
pub struct RunOutcome {
    pub run_id: String,
    pub content: String,
    pub provider: String,
    pub requested_model: String,
    pub served_model: String,
    pub serving_endpoint: Option<String>,
    pub generation_id: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: Option<u64>,
    pub cache_read_state: &'static str,
    pub cache_mechanism: CacheMechanism,
    pub computed_usd: Option<f64>,
    pub pricing_available: bool,
    pub provider_cost_usd: Option<f64>,
    pub fallback_used: bool,
    pub fallback_index: u32,
    pub variant: Option<String>,
    pub zdr: bool,
    pub rule_id: String,
    pub reason: String,
    pub tier: Tier,
    pub price_source: String,
}

impl RunOutcome {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("run_id", Json::string(&self.run_id)),
            ("content", Json::string(&self.content)),
            ("provider", Json::string(&self.provider)),
            ("requested_model", Json::string(&self.requested_model)),
            ("served_model", Json::string(&self.served_model)),
            (
                "serving_endpoint",
                Json::from(self.serving_endpoint.clone()),
            ),
            ("generation_id", Json::from(self.generation_id.clone())),
            ("input_tokens", Json::from(self.input_tokens)),
            ("output_tokens", Json::from(self.output_tokens)),
            ("cached_input_tokens", Json::from(self.cached_input_tokens)),
            ("cache_read_state", Json::string(self.cache_read_state)),
            (
                "cache_mechanism",
                Json::string(self.cache_mechanism.as_str()),
            ),
            ("computed_usd", Json::from(self.computed_usd)),
            ("pricing_available", Json::from(self.pricing_available)),
            ("provider_cost_usd", Json::from(self.provider_cost_usd)),
            ("fallback_used", Json::from(self.fallback_used)),
            ("fallback_index", Json::from(self.fallback_index)),
            ("variant", Json::from(self.variant.clone())),
            ("zdr", Json::from(self.zdr)),
            ("rule_id", Json::string(&self.rule_id)),
            ("reason", Json::string(&self.reason)),
            ("tier", Json::string(self.tier.as_str())),
            ("price_source", Json::string(&self.price_source)),
        ])
    }
}
