//! Catalog entry JSON builders split from the main read model.

use crate::json::Json;

use super::{ProviderDefinition, ProviderProtocol, RuntimeId};

fn strings<'a>(items: impl Iterator<Item = &'a str>) -> Json {
    Json::Array(items.map(Json::string).collect())
}

fn auth_kinds(definition: &ProviderDefinition) -> Json {
    strings(definition.auth_methods.iter().map(|kind| kind.as_str()))
}

fn runtime_ids(runtimes: &[RuntimeId]) -> Json {
    strings(runtimes.iter().map(|id| id.as_str()))
}

pub(super) fn identity_entries(
    definition: &ProviderDefinition,
    protocol: ProviderProtocol,
    status: &str,
    connected: bool,
    runtimes: &[RuntimeId],
) -> Vec<(String, Json)> {
    let mut entries = core_identity(definition, protocol, status, connected);
    entries.extend(integration_identity(definition, runtimes));
    entries
}

fn core_identity(
    definition: &ProviderDefinition,
    protocol: ProviderProtocol,
    status: &str,
    connected: bool,
) -> Vec<(String, Json)> {
    let rows = [
        ("id", Json::string(&definition.id)),
        ("name", Json::string(&definition.display_name)),
        ("category", Json::string(super::category_of(definition))),
        ("kind", Json::string(definition.kind.as_str())),
        ("protocol", Json::string(protocol.as_str())),
        ("status", Json::string(status)),
        ("connected", Json::from(connected)),
        ("local", Json::from(definition.local)),
        ("plan", Json::from(definition.plan)),
        (
            "prohibited_reason",
            Json::from(definition.prohibited_reason.clone()),
        ),
    ];
    owned_rows(rows)
}

fn integration_identity(
    definition: &ProviderDefinition,
    runtimes: &[RuntimeId],
) -> Vec<(String, Json)> {
    let routes = Json::Array(
        definition
            .auth_routes
            .iter()
            .map(|route| route.to_json())
            .collect(),
    );
    let rows = [
        ("group", Json::string(definition.group.as_str())),
        (
            "integration_status",
            Json::string(definition.status.as_str()),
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
            "aliases",
            strings(definition.aliases.iter().map(String::as_str)),
        ),
        ("auth_routes", routes),
        (
            "declared_capabilities",
            strings(
                definition
                    .declared_capabilities
                    .iter()
                    .map(|name| name.as_str()),
            ),
        ),
        (
            "not_wired",
            strings(definition.not_wired.iter().map(|name| name.as_str())),
        ),
        ("auth_methods", auth_kinds(definition)),
        ("runtimes", runtime_ids(runtimes)),
    ];
    owned_rows(rows)
}

fn owned_rows<const N: usize>(rows: [(&str, Json); N]) -> Vec<(String, Json)> {
    rows.into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

pub(super) fn detail_entries(
    entries: &mut Vec<(String, Json)>,
    definition: &ProviderDefinition,
    record: Option<&super::ProviderRecord>,
    models: Vec<Json>,
) {
    let region = record
        .and_then(|record| record.provider.region.clone())
        .or_else(|| definition.region.clone());
    let endpoints = Json::Array(
        definition
            .endpoints
            .iter()
            .map(|endpoint| endpoint.to_json())
            .collect(),
    );
    let rows = [
        ("models", Json::Array(models)),
        ("region", Json::from(region)),
        (
            "supports_responses_api",
            Json::from(definition.supports_responses_api),
        ),
        (
            "pricing_source",
            Json::from(definition.pricing_source.clone()),
        ),
        (
            "session_header",
            Json::from(definition.session_header.clone()),
        ),
        (
            "default_model",
            Json::from(definition.default_model.clone()),
        ),
        ("endpoints", endpoints),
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
    entries.extend(
        rows.into_iter()
            .map(|(key, value)| (key.to_string(), value)),
    );
}
