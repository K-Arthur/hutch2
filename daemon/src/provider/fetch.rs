use std::path::Path;

use crate::time::now_rfc3339;

use super::credentials::CredentialStore;
use super::http::HttpTransport;
use super::metadata::{self, ModelSpec};
use super::store_config;
use super::types::*;
use super::validate::validate_provider_record;

#[derive(Clone, Debug, Default)]
pub struct FetchOptions {
    pub provider_id: String,
    pub kind: Option<ProviderKind>,
    pub display_name: Option<String>,
    pub api_base: Option<String>,
    pub auth_method: Option<AuthMethod>,
    pub credential_ref: Option<String>,
    pub models: Vec<ModelSpec>,
    pub sort: Option<String>,
    pub region: Option<String>,
    pub organization: Option<String>,
    pub project: Option<String>,
    pub api_version: Option<String>,
    pub headers: Vec<(String, String)>,
}

pub fn fetch_provider(
    app_data: &Path,
    options: FetchOptions,
    transport: &dyn HttpTransport,
    credentials: &dyn CredentialStore,
) -> Result<ProviderRecord, String> {
    let path = store_config::provider_path(app_data, &options.provider_id);
    let existing = if path.exists() {
        Some(store_config::load_provider_file(&path)?)
    } else {
        None
    };
    let mut provider = provider_info(&options, existing.as_ref())?;
    enrich_provider(&mut provider);
    let models = model_specs(&options, existing.as_ref())?;
    let mut fetched = metadata::fetch_models(&provider, &models, transport, credentials)?;
    if provider.kind.supports_responses_api() {
        let secret = metadata::resolve_secret(&provider, credentials)
            .ok()
            .flatten();
        probe_responses(&provider, secret.as_deref(), &mut fetched, transport);
    }
    enrich_models(&provider, &mut fetched);
    let fetched_at = now_rfc3339();
    let mut record = match existing {
        Some(record) => ProviderRecord {
            contract_version: CONTRACT_VERSION.to_string(),
            provider,
            fetched_at,
            models: fetched,
            ..record
        },
        None => ProviderRecord {
            contract_version: CONTRACT_VERSION.to_string(),
            provider,
            fetched_at,
            models: fetched,
            routing: RoutingConfig {
                sort: options.sort.unwrap_or_else(|| "price".to_string()),
                ..default_routing()
            },
            fallbacks: Vec::new(),
            variants: default_variants(options.kind.unwrap_or(ProviderKind::Other)),
            zdr: default_zdr(options.kind.unwrap_or(ProviderKind::Other)),
            bot_keys: Vec::new(),
        },
    };
    if !matches!(
        record.routing.sort.as_str(),
        "price" | "throughput" | "latency"
    ) {
        return Err(format!("unknown sort {}", record.routing.sort));
    }
    record.provider.id = options.provider_id;
    validate_provider_record(&record)?;
    store_config::write_provider_record(app_data, &record)?;
    Ok(record)
}

fn enrich_provider(provider: &mut ProviderInfo) {
    let definition = super::definition::for_provider(provider);
    if provider.protocol.is_none() {
        provider.protocol = Some(definition.protocol.as_str().to_string());
    }
    if provider.runtimes.is_empty() {
        provider.runtimes = definition
            .runtimes
            .iter()
            .map(|runtime| runtime.as_str().to_string())
            .collect();
    }
}

fn enrich_models(provider: &ProviderInfo, models: &mut [ModelMetadata]) {
    let definition = super::definition::for_provider(provider);
    for model in models {
        let identity = super::model::identity_for(&provider.id, provider.kind, model);
        if model.canonical_id.is_none() {
            model.canonical_id = Some(identity.canonical_id);
        }
        if model.aliases.is_empty() {
            model.aliases = identity.aliases;
        }
        if model.route_capabilities.is_empty() {
            let routes: Vec<super::model::ModelRouteCapability> = definition
                .runtimes
                .iter()
                .map(|id| {
                    let runtime = super::runtime::find(*id);
                    super::model::ModelRouteCapability {
                        runtime: runtime.id.as_str().to_string(),
                        capabilities: super::model::route_capability_matrix(
                            &definition,
                            &runtime,
                            provider,
                            model,
                        ),
                    }
                })
                .collect();
            model.route_capabilities = routes;
        }
    }
}

fn probe_responses(
    provider: &ProviderInfo,
    secret: Option<&str>,
    models: &mut [ModelMetadata],
    transport: &dyn HttpTransport,
) {
    for model in models {
        if model.responses_api.is_some() {
            continue;
        }
        let Ok(api) =
            super::responses::probe::probe_capability(provider, &model.id, secret, transport)
        else {
            continue;
        };
        model.responses_api = Some(api);
        model.execution_modes =
            crate::provider::capability::verified_execution_modes(model.responses_api.as_ref());
    }
}

fn provider_info(
    options: &FetchOptions,
    existing: Option<&ProviderRecord>,
) -> Result<ProviderInfo, String> {
    let kind = options
        .kind
        .or_else(|| existing.map(|record| record.provider.kind))
        .ok_or("--kind is required for a new provider")?;
    let method = options
        .auth_method
        .or_else(|| existing.map(|record| record.provider.auth.method))
        .unwrap_or(if kind.is_local() {
            AuthMethod::None
        } else {
            AuthMethod::ApiKey
        });
    let credential_ref = options
        .credential_ref
        .clone()
        .or_else(|| existing.map(|record| record.provider.auth.credential_ref.clone()))
        .unwrap_or_else(|| {
            if method == AuthMethod::None {
                "env:HUTCH_LOCAL_AUTH_NONE".to_string()
            } else {
                String::new()
            }
        });
    if credential_ref.is_empty() {
        return Err("--credential-ref is required for a new provider".to_string());
    }
    let mut provider = ProviderInfo {
        id: options.provider_id.clone(),
        kind,
        display_name: options
            .display_name
            .clone()
            .or_else(|| existing.map(|record| record.provider.display_name.clone()))
            .unwrap_or_else(|| options.provider_id.clone()),
        api_base: options
            .api_base
            .clone()
            .or_else(|| existing.map(|record| record.provider.api_base.clone()))
            .ok_or("--api-base is required for a new provider")?,
        auth: ProviderAuth {
            method,
            credential_ref,
        },
        ..Default::default()
    };
    apply_scoped_settings(&mut provider, options, existing);
    Ok(provider)
}

fn apply_scoped_settings(
    provider: &mut ProviderInfo,
    options: &FetchOptions,
    existing: Option<&ProviderRecord>,
) {
    provider.region = pick(&options.region, existing, |info| &info.region);
    provider.organization = pick(&options.organization, existing, |info| &info.organization);
    provider.project = pick(&options.project, existing, |info| &info.project);
    provider.api_version = pick(&options.api_version, existing, |info| &info.api_version);
    provider.headers = if options.headers.is_empty() {
        existing
            .map(|record| record.provider.headers.clone())
            .unwrap_or_default()
    } else {
        options.headers.clone()
    };
}

fn pick(
    value: &Option<String>,
    existing: Option<&ProviderRecord>,
    get: fn(&ProviderInfo) -> &Option<String>,
) -> Option<String> {
    value
        .clone()
        .or_else(|| existing.and_then(|record| get(&record.provider).clone()))
}

fn model_specs(
    options: &FetchOptions,
    existing: Option<&ProviderRecord>,
) -> Result<Vec<ModelSpec>, String> {
    if !options.models.is_empty() {
        return Ok(options.models.clone());
    }
    existing
        .map(|record| {
            record
                .models
                .iter()
                .map(|model| ModelSpec {
                    id: model.id.clone(),
                    tier: model.tier,
                })
                .collect()
        })
        .filter(|specs: &Vec<ModelSpec>| !specs.is_empty())
        .ok_or_else(|| "--model ID[=TIER] is required for a new provider".to_string())
}
