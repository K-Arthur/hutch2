//! JSON read model for provider definitions.

use crate::json::Json;

use super::{AuthRoute, EndpointVariant, ProviderDefinition};

impl ProviderDefinition {
    /// JSON read model for the provider catalog. References only, no secrets.
    pub fn to_json(&self) -> Json {
        let mut entries = identity_entries(self);
        entries.extend(route_entries(self));
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        Json::Object(entries)
    }
}

fn identity_entries(definition: &ProviderDefinition) -> Vec<(String, Json)> {
    use Json;
    let rows = [
        ("id", Json::string(&definition.id)),
        ("name", Json::string(&definition.display_name)),
        ("kind", Json::string(definition.kind.as_str())),
        ("group", Json::string(definition.group.as_str())),
        ("status", Json::string(definition.status.as_str())),
        ("protocol", Json::string(definition.protocol.as_str())),
        ("api_base", Json::from(definition.api_base.clone())),
        ("models_url", Json::from(definition.models_url.clone())),
        (
            "pricing_source",
            Json::from(definition.pricing_source.clone()),
        ),
        ("local", Json::from(definition.local)),
        ("plan", Json::from(definition.plan)),
        ("region", Json::from(definition.region.clone())),
        (
            "default_model",
            Json::from(definition.default_model.clone()),
        ),
    ];
    let mut entries = owned(rows);
    let rest = [
        (
            "prohibited_reason",
            Json::from(definition.prohibited_reason.clone()),
        ),
        (
            "supports_responses_api",
            Json::from(definition.supports_responses_api),
        ),
        (
            "compatible_of",
            Json::from(definition.compatible_of.clone()),
        ),
        ("billing", Json::string(definition.billing.as_str())),
        (
            "models_shape",
            Json::string(definition.models_shape.as_str()),
        ),
        (
            "organization_header",
            Json::from(definition.organization_header.clone()),
        ),
        (
            "project_header",
            Json::from(definition.project_header.clone()),
        ),
        ("api_version", Json::from(definition.api_version.clone())),
        ("notes", Json::string(&definition.notes)),
    ];
    entries.extend(owned(rest));
    entries
}

fn route_entries(definition: &ProviderDefinition) -> Vec<(String, Json)> {
    let mut entries = auth_entries(definition);
    entries.extend(capability_entries(definition));
    entries
}

fn auth_entries(definition: &ProviderDefinition) -> Vec<(String, Json)> {
    use Json;
    let auth = [
        (
            "auth_methods",
            Json::Array(
                definition
                    .auth_methods
                    .iter()
                    .map(|kind| Json::string(kind.as_str()))
                    .collect(),
            ),
        ),
        (
            "auth_routes",
            Json::Array(
                definition
                    .auth_routes
                    .iter()
                    .map(AuthRoute::to_json)
                    .collect(),
            ),
        ),
        (
            "runtimes",
            Json::Array(
                definition
                    .runtimes
                    .iter()
                    .map(|kind| Json::string(kind.as_str()))
                    .collect(),
            ),
        ),
        (
            "aliases",
            Json::Array(definition.aliases.iter().map(Json::string).collect()),
        ),
    ];
    owned(auth)
}

fn capability_entries(definition: &ProviderDefinition) -> Vec<(String, Json)> {
    use Json;
    let rows = [
        (
            "capabilities",
            Json::Array(
                definition
                    .declared_capabilities
                    .iter()
                    .map(|name| Json::string(name.as_str()))
                    .collect(),
            ),
        ),
        (
            "not_wired",
            Json::Array(
                definition
                    .not_wired
                    .iter()
                    .map(|name| Json::string(name.as_str()))
                    .collect(),
            ),
        ),
        (
            "endpoints",
            Json::Array(
                definition
                    .endpoints
                    .iter()
                    .map(EndpointVariant::to_json)
                    .collect(),
            ),
        ),
    ];
    owned(rows)
}

fn owned<const N: usize>(rows: [(&str, Json); N]) -> Vec<(String, Json)> {
    rows.into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}
