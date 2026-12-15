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

pub fn model_unit_prices(model: &ModelMetadata, cached_input_tokens: u64) -> Option<UnitPrices> {
    let cache_read = match model.pricing.cache_read_per_token {
        Some(value) => value,
        None if cached_input_tokens == 0 => 0.0,
        None => return None,
    };
    finite_non_negative(model.pricing.prompt_per_token)
        .zip(finite_non_negative(model.pricing.completion_per_token))
        .map(|(prompt, completion)| UnitPrices {
            prompt,
            completion,
            cache_read,
        })
}

pub fn endpoint_unit_prices(
    rates: &[EndpointRate],
    serving_endpoint: &str,
    service_tier: Option<&str>,
    cached_input_tokens: u64,
) -> Option<UnitPrices> {
    let by_provider: Vec<&EndpointRate> = rates
        .iter()
        .filter(|rate| rate.provider_name.eq_ignore_ascii_case(serving_endpoint))
        .collect();
    if by_provider.is_empty() {
        return None;
    }
    let matches = narrow_service_tier(&by_provider, service_tier);
    if matches.is_empty() {
        return None;
    }
    let first = matches.first()?;
    let cache_read = match first.cache_read_per_token {
        Some(value) => value,
        None if cached_input_tokens == 0 => 0.0,
        None => return None,
    };
    let prices = UnitPrices {
        prompt: finite_non_negative(first.prompt_per_token)?,
        completion: finite_non_negative(first.completion_per_token)?,
        cache_read,
    };
    if matches.iter().any(|rate| {
        rate.prompt_per_token != prices.prompt
            || rate.completion_per_token != prices.completion
            || rate.cache_read_per_token.unwrap_or(cache_read) != prices.cache_read
    }) {
        return None;
    }
    Some(prices)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::metadata::EndpointRate;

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
