//! C4 v1.1 validation additions: optional cache-write pricing and per-model
//! context limits, accepting both 1.0.0 and 1.1.0 provider capability records.

use super::types::*;

pub(super) fn validate_contract_version(version: &str) -> Result<(), String> {
    if super::migrate::is_supported(version) {
        return Ok(());
    }
    Err(format!(
        "provider record contract_version must be one of {}",
        super::migrate::supported_contract_versions().join(", ")
    ))
}

pub(super) fn validate_model_limits(model: &ModelMetadata) -> Result<(), String> {
    if model.hard_limit_tokens == Some(0) || model.output_cap_tokens == Some(0) {
        return Err(format!(
            "model {} context limit overrides must be positive",
            model.id
        ));
    }
    Ok(())
}

pub(super) fn validate_cache_write_price(model: &ModelMetadata) -> Result<(), String> {
    if let Some(cache) = model.pricing.cache_write_per_token
        && (!cache.is_finite() || cache < 0.0)
    {
        return Err(format!(
            "model {} cache-write pricing must be non-negative",
            model.id
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{parse, validate};

    #[test]
    fn accepts_v14_c4_records_and_prior_version() {
        let text = include_str!("../../../contracts/conformance/v1.4-c4.json");
        let value = crate::json::parse(text).expect("c4 json");
        let items = value.as_array().expect("c4 array");
        assert_eq!(items.len(), 2);
        for item in items {
            let record = parse::parse_provider_record(item).expect("parse c4");
            validate::validate_provider_record(&record).expect("validate c4");
        }
    }
}
