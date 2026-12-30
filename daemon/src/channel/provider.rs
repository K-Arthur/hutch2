use std::net::TcpStream;
use std::sync::Arc;

use crate::provider::key_limits_json;

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn extension_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() >= 2 && parts[0] == "v1" && parts[1] == "skills" {
        return super::skills::route(state, request, stream, parts);
    }
    if parts == ["v1", "extensions", "sources"] && request.method == "GET" {
        let sources = crate::extension_sources::to_json();
        routes::respond(stream, 200, &sources);
        return Some(Ok(()));
    }
    if parts.len() >= 2 && parts[0] == "v1" && parts[1] == "plugins" {
        return Some(super::plugins::route(state, request, stream, parts));
    }
    if parts.len() >= 2 && parts[0] == "v1" && parts[1] == "mcp" {
        return super::mcp::route(state, request, stream, parts);
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "policy" && parts[2] == "caps" {
        return Some(super::caps::route(state, request, stream));
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "providers" && parts[2] == "keys" {
        return Some(route(state, request, stream));
    }
    if let Some(result) = super::providers::route(state, request, stream, parts) {
        return Some(result);
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "housekeeping" && parts[2] == "routes" {
        return Some(super::housekeeping::route(state, request, stream));
    }
    if parts.len() == 3 && parts[0] == "v1" && parts[1] == "private" && parts[2] == "model" {
        return Some(super::private_route::model(state, request, stream));
    }
    if parts.len() >= 2 && parts[0] == "v1" && parts[1] == "bots" {
        return Some(super::bots::route(state, request, stream, parts));
    }
    None
}

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/providers/keys"),
        );
        return Ok(());
    }
    let store = routes::store(state)?;
    let Some(app_data) = store
        .path()
        .parent()
        .and_then(|directory| directory.parent())
    else {
        routes::respond_problem(
            stream,
            502,
            Problem::new(
                "provider_config_unavailable",
                "cannot derive the app-data directory from the store path",
            ),
        );
        return Ok(());
    };
    match state.config_cache.providers(app_data) {
        Ok(providers) => {
            routes::respond(stream, 200, &key_limits_json(&providers));
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("provider_config_unavailable", error),
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Json;
    use crate::provider::types::*;

    #[test]
    fn key_limit_records_match_the_dashboard_shape() {
        let mut providers = std::collections::BTreeMap::new();
        providers.insert(
            "openrouter".to_string(),
            ProviderRecord {
                contract_version: CONTRACT_VERSION.to_string(),
                provider: ProviderInfo {
                    id: "openrouter".to_string(),
                    kind: ProviderKind::OpenRouter,
                    display_name: "OpenRouter".to_string(),
                    api_base: "https://openrouter.ai/api/v1".to_string(),
                    auth: ProviderAuth {
                        method: AuthMethod::ApiKey,
                        credential_ref: "env:KEY".to_string(),
                    },
                    ..Default::default()
                },
                fetched_at: "2026-12-15T00:00:00Z".to_string(),
                models: Vec::new(),
                routing: default_routing(),
                fallbacks: Vec::new(),
                variants: default_variants(ProviderKind::OpenRouter),
                zdr: default_zdr(ProviderKind::OpenRouter),
                bot_keys: vec![BotKey {
                    bot_id: "default".to_string(),
                    key_ref: "keychain:hutch/openrouter/default".to_string(),
                    provider_spend_limit_usd: 2.0,
                    limit_enforced_by: "provider".to_string(),
                    hutch_cap_usd: Some(0.5),
                }],
            },
        );
        let value = key_limits_json(&providers);
        assert_eq!(
            value
                .get("records")
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(1)
        );
        let record = &value
            .get("records")
            .and_then(Json::as_array)
            .expect("records")[0];
        assert_eq!(
            record
                .get("provider_spend_limit_usd")
                .and_then(Json::as_f64),
            Some(2.0)
        );
        assert_eq!(
            record.get("hutch_cap_usd").and_then(Json::as_f64),
            Some(0.5)
        );
    }
}
