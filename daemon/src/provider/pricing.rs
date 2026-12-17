use crate::store::UnitPrices;

use super::metadata::EndpointRate;
use super::types::ModelMetadata;

pub fn base_model_id(model: &str) -> &str {
    for variant in [":floor", ":nitro", ":exacto", ":free"] {
        if let Some(base) = model.strip_suffix(variant) {
            return base;
        }
    }
    model
}

pub fn request_model(model: &str, variant: Option<&str>) -> String {
    match variant {
        Some(variant) if !model.ends_with(variant) => format!("{model}{variant}"),
        _ => model.to_string(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedPricing {
    pub unit_prices: Option<UnitPrices>,
    pub cache_rate: Option<f64>,
    pub cache_write_rate: Option<f64>,
}

impl ResolvedPricing {
    pub fn unknown() -> Self {
        Self {
            unit_prices: None,
            cache_rate: None,
            cache_write_rate: None,
        }
    }

    /// Attach cache-write pricing from the live rate sheet. When writes were
    /// measured but no write rate was available, the whole call stays
    /// unknown-cost rather than pricing writes at the prompt rate.
    pub fn with_cache_write(mut self, tokens: u64, rate: Option<f64>) -> Self {
        if tokens == 0 {
            return self;
        }
        let rate = finite_optional(rate);
        if rate.is_none() {
            self.unit_prices = None;
        }
        self.cache_write_rate = rate;
        self
    }
}

pub fn model_pricing(model: &ModelMetadata, cached_input_tokens: u64) -> ResolvedPricing {
    let cache_rate = finite_optional(model.pricing.cache_read_per_token);
    ResolvedPricing {
        unit_prices: unit_prices(
            model.pricing.prompt_per_token,
            model.pricing.completion_per_token,
            cache_rate,
            cached_input_tokens,
        ),
        cache_rate,
        cache_write_rate: None,
    }
}

pub fn endpoint_pricing(
    rates: &[EndpointRate],
    serving_endpoint: &str,
    service_tier: Option<&str>,
    cached_input_tokens: u64,
) -> ResolvedPricing {
    let matches = matching_rates(rates, serving_endpoint, service_tier);
    let Some(first) = matches.first().copied() else {
        return ResolvedPricing::unknown();
    };
    let unambiguous = matches.iter().all(|rate| {
        rate.prompt_per_token == first.prompt_per_token
            && rate.completion_per_token == first.completion_per_token
            && rate.cache_read_per_token == first.cache_read_per_token
    });
    if !unambiguous {
        return ResolvedPricing::unknown();
    }
    let cache_rate = finite_optional(first.cache_read_per_token);
    ResolvedPricing {
        unit_prices: unit_prices(
            first.prompt_per_token,
            first.completion_per_token,
            cache_rate,
            cached_input_tokens,
        ),
        cache_rate,
        cache_write_rate: None,
    }
}

fn unit_prices(
    prompt: f64,
    completion: f64,
    cache_rate: Option<f64>,
    cached_input_tokens: u64,
) -> Option<UnitPrices> {
    let cache_read = match cache_rate {
        Some(value) => value,
        None if cached_input_tokens == 0 => 0.0,
        None => return None,
    };
    finite_non_negative(prompt)
        .zip(finite_non_negative(completion))
        .map(|(prompt, completion)| UnitPrices {
            prompt,
            completion,
            cache_read,
        })
}

fn matching_rates<'a>(
    rates: &'a [EndpointRate],
    serving_endpoint: &str,
    service_tier: Option<&str>,
) -> Vec<&'a EndpointRate> {
    let by_provider: Vec<&EndpointRate> = rates
        .iter()
        .filter(|rate| rate.provider_name.eq_ignore_ascii_case(serving_endpoint))
        .collect();
    if by_provider.is_empty() {
        return Vec::new();
    }
    narrow_service_tier(&by_provider, service_tier)
}

fn narrow_service_tier<'a>(
    rates: &[&'a EndpointRate],
    service_tier: Option<&str>,
) -> Vec<&'a EndpointRate> {
    match service_tier {
        Some(tier) => rates
            .iter()
            .copied()
            .filter(|rate| rate.service_tier.as_deref() == Some(tier))
            .collect(),
        None => {
            let standard: Vec<&EndpointRate> = rates
                .iter()
                .copied()
                .filter(|rate| rate.service_tier.is_none())
                .collect();
            if standard.is_empty() {
                rates.to_vec()
            } else {
                standard
            }
        }
    }
}

fn finite_non_negative(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.0).then_some(value)
}

fn finite_optional(value: Option<f64>) -> Option<f64> {
    value.and_then(finite_non_negative)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::metadata::EndpointRate;

    fn endpoint_unit_prices(
        rates: &[EndpointRate],
        serving_endpoint: &str,
        service_tier: Option<&str>,
        cached_input_tokens: u64,
    ) -> Option<UnitPrices> {
        endpoint_pricing(rates, serving_endpoint, service_tier, cached_input_tokens).unit_prices
    }

    #[test]
    fn variant_suffixes_are_stripped_for_metadata_lookups() {
        assert_eq!(base_model_id("vendor/model"), "vendor/model");
        assert_eq!(base_model_id("vendor/model:floor"), "vendor/model");
        assert_eq!(
            request_model("vendor/model", Some(":nitro")),
            "vendor/model:nitro"
        );
    }

    #[test]
    fn endpoint_rates_must_be_unambiguous() {
        let rates = vec![
            EndpointRate {
                provider_name: "Relace".to_string(),
                service_tier: None,
                prompt_per_token: 0.00000002,
                completion_per_token: 0.0000005,
                cache_read_per_token: Some(0.000000015),
            },
            EndpointRate {
                provider_name: "Wafer".to_string(),
                service_tier: None,
                prompt_per_token: 0.000000036,
                completion_per_token: 0.0000005,
                cache_read_per_token: Some(0.00000001),
            },
        ];
        let prices = endpoint_unit_prices(&rates, "Relace", None, 0).expect("relace price");
        assert_eq!(prices.prompt, 0.00000002);
        assert!(endpoint_unit_prices(&rates, "Unknown", None, 0).is_none());
        let duplicate = vec![
            rates[0].clone(),
            EndpointRate {
                provider_name: "Relace".to_string(),
                service_tier: None,
                prompt_per_token: 0.00000003,
                completion_per_token: 0.0000005,
                cache_read_per_token: None,
            },
        ];
        assert!(endpoint_unit_prices(&duplicate, "Relace", None, 0).is_none());
        let tiers = vec![
            EndpointRate {
                provider_name: "Relace".to_string(),
                service_tier: Some("priority".to_string()),
                prompt_per_token: 0.00000002,
                completion_per_token: 0.0000005,
                cache_read_per_token: Some(0.000000015),
            },
            EndpointRate {
                provider_name: "Relace".to_string(),
                service_tier: None,
                prompt_per_token: 0.00000008,
                completion_per_token: 0.0000001,
                cache_read_per_token: Some(0.000000006),
            },
        ];
        assert_eq!(
            endpoint_unit_prices(&tiers, "Relace", Some("priority"), 0)
                .expect("priority")
                .prompt,
            0.00000002
        );
        assert_eq!(
            endpoint_unit_prices(&tiers, "Relace", None, 0)
                .expect("standard")
                .prompt,
            0.00000008
        );
    }
}
