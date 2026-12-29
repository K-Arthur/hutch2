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
    use crate::json::Json;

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

    #[test]
    fn parses_validates_and_round_trips_v13_identity_and_route_capabilities() {
        let text = include_str!("../../../contracts/conformance/v1.3-c4.json");
        let value = crate::json::parse(text).expect("c4 json");
        let item = &value.as_array().expect("array")[0];
        let record = parse::parse_provider_record(item).expect("parse v13");
        validate::validate_provider_record(&record).expect("validate v13");
        assert_eq!(
            record.provider.protocol.as_deref(),
            Some("openai_chat_completions")
        );
        assert_eq!(record.provider.runtimes, vec!["hutch_direct"]);
        assert_eq!(record.models[0].canonical_id.as_deref(), Some("gpt-5.1"));
        assert_eq!(record.models[0].aliases.len(), 2);
        assert_eq!(record.models[0].route_capabilities.len(), 1);
        let encoded = crate::provider::provider_record_to_json(&record);
        let encoded_text = encoded.to_string();
        assert!(encoded_text.contains("route_capabilities"));
        assert!(encoded_text.contains("canonical_id"));
        let reparsed = parse::parse_provider_record(&encoded).expect("reparse");
        validate::validate_provider_record(&reparsed).expect("revalidate");
    }

    #[test]
    fn rejects_unknown_protocol_runtime_and_capability() {
        let text = include_str!("../../../contracts/conformance/v1.3-c4.json");
        let base = crate::json::parse(text).expect("json");
        let item = &base.as_array().expect("array")[0];
        for (path, value) in [
            ("protocol", Json::string("magic_protocol")),
            ("runtimes", Json::Array(vec![Json::string("time_travel")])),
        ] {
            let copy = with_provider_field(item, path, value);
            assert!(parse::parse_provider_record(&copy).is_err());
        }
        let copy = with_unknown_capability(item);
        assert!(parse::parse_provider_record(&copy).is_err());
    }

    fn with_provider_field(item: &Json, path: &str, value: Json) -> Json {
        let mut copy = item.clone();
        let Json::Object(entries) = &mut copy else {
            panic!("object");
        };
        let provider = entries
            .iter_mut()
            .find(|(key, _)| key == "provider")
            .expect("provider");
        let Json::Object(provider_entries) = &mut provider.1 else {
            panic!("provider");
        };
        let entry = provider_entries
            .iter_mut()
            .find(|(key, _)| key == path)
            .expect("field");
        entry.1 = value;
        copy
    }

    fn with_unknown_capability(item: &Json) -> Json {
        let mut copy = item.clone();
        let Json::Object(entries) = &mut copy else {
            panic!("object");
        };
        let models = entries
            .iter_mut()
            .find(|(key, _)| key == "models")
            .expect("models");
        let Json::Array(models) = &mut models.1 else {
            panic!("models");
        };
        let Json::Object(model_entries) = &mut models[0] else {
            panic!("model");
        };
        let routes = model_entries
            .iter_mut()
            .find(|(key, _)| key == "route_capabilities")
            .expect("routes");
        let Json::Array(routes) = &mut routes.1 else {
            panic!("routes");
        };
        let Json::Object(route_entries) = &mut routes[0] else {
            panic!("route");
        };
        let caps = route_entries
            .iter_mut()
            .find(|(key, _)| key == "capabilities")
            .expect("caps");
        let Json::Object(cap_entries) = &mut caps.1 else {
            panic!("caps");
        };
        cap_entries.push(("teleportation".to_string(), Json::Bool(true)));
        copy
    }
}
