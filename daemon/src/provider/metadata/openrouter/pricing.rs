//! OpenRouter model-level pricing defaults for C4 v1.1 records.

use crate::provider::types::Pricing;

pub(super) fn openrouter_pricing(
    fetched_at: &str,
    prompt: f64,
    completion: f64,
    cache_read: Option<f64>,
) -> Pricing {
    Pricing {
        currency: "USD".to_string(),
        source: "provider_models_api".to_string(),
        fetched_at: fetched_at.to_string(),
        prompt_per_token: prompt,
        completion_per_token: completion,
        cache_read_per_token: cache_read,
        cache_write_per_token: None,
        endpoint: None,
        model_level: true,
    }
}
