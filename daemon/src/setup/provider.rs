use std::path::Path;
use std::sync::Arc;

use crate::json::Json;
use crate::provider::types::*;
use crate::provider::{
    CredentialStore, FetchOptions, HttpTransport, LocalModel, ModelSpec, ProviderInfo,
    fetch_provider, metadata,
};
use crate::store::Store;

use super::router::{connection_test, upsert_router, write_connected_marker};
use super::{SetupError, catalog};

pub use super::provider_keys::{
    check_provider, clear_connected_marker, connect_setup_provider, disconnect_provider,
};

pub struct ConnectOutcome {
    pub provider: String,
    pub model: Option<String>,
    pub kind: String,
    pub key_ref: Option<String>,
    pub local: bool,
    pub running: bool,
    pub models: Vec<LocalModel>,
    pub test_run: Option<Json>,
}

impl ConnectOutcome {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("connected", Json::from(self.test_run.is_some())),
            ("running", Json::from(self.running)),
            ("provider", Json::string(&self.provider)),
            ("model", Json::from(self.model.clone())),
            ("kind", Json::string(&self.kind)),
            ("local", Json::from(self.local)),
            ("key_ref", Json::from(self.key_ref.clone())),
            ("models", models_json(&self.models)),
            ("test_run", Json::from(self.test_run.clone())),
        ])
    }
}

pub fn models_json(models: &[LocalModel]) -> Json {
    Json::Array(
        models
            .iter()
            .map(|model| {
                Json::object(vec![
                    ("id", Json::string(&model.id)),
                    ("context_length", Json::from(model.context_length)),
                    ("state", Json::from(model.state.clone())),
                ])
            })
            .collect(),
    )
}

pub fn connect_hosted(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::HostedProfile,
    raw_key: &str,
    model: Option<&str>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<ConnectOutcome, SetupError> {
    let key = validate_key(raw_key)?;
    let key_ref = catalog::credential_ref(&profile);
    let model = hosted_model(profile, &key_ref, model, &key, transport.as_ref())?;
    let previous = credentials
        .provider_key_resolve(&key_ref)
        .ok()
        .filter(|value| !value.is_empty());
    credentials
        .provider_key_store(&key_ref, &key)
        .map_err(super::storage_error)?;
    let test_run = match connect_hosted_run(
        app_data,
        store,
        profile,
        &model,
        &key,
        &key_ref,
        transport,
        Arc::clone(&credentials),
    ) {
        Ok(run) => run,
        Err(error) => {
            restore_key(credentials.as_ref(), &key_ref, previous.as_deref());
            return Err(error);
        }
    };
    if let Err(error) = write_connected_marker(
        app_data,
        profile.id,
        &model,
        profile.kind.as_str(),
        &test_run,
    ) {
        restore_key(credentials.as_ref(), &key_ref, previous.as_deref());
        return Err(error);
    }
    Ok(ConnectOutcome {
        provider: profile.id.to_string(),
        model: Some(model),
        kind: profile.kind.as_str().to_string(),
        key_ref: Some(key_ref),
        local: false,
        running: true,
        models: Vec::new(),
        test_run: Some(test_run),
    })
}

#[allow(clippy::too_many_arguments)]
fn connect_hosted_run(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::HostedProfile,
    model: &str,
    key: &str,
    key_ref: &str,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<Json, SetupError> {
    let fetch = hosted_fetch(&profile, key_ref, model);
    fetch_provider(app_data, fetch, transport.as_ref(), credentials.as_ref())
        .map_err(|error| provider_failure(error, key))?;
    upsert_router(app_data, profile.id, model, Tier::Balanced)?;
    connection_test(app_data, store, transport, credentials, key)
}

#[allow(clippy::too_many_arguments)]
pub fn connect_local(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::LocalProfile,
    api_base: Option<&str>,
    model: Option<&str>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<ConnectOutcome, SetupError> {
    let api_base = catalog::local_api_base(&profile, api_base)?;
    let info = local_info(&profile, &api_base);
    let models = metadata::list_local_models(&info, transport.as_ref())
        .map_err(|error| local_failure(&profile, &api_base, error))?;
    if models.is_empty() {
        return Err(SetupError::conflict(
            "local_no_models",
            format!(
                "{} is running at {api_base} but serves no models; pull one first",
                profile.display_name
            ),
        ));
    }
    let selected = model
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let Some(selected) = selected else {
        return Ok(probe_outcome(&profile, models));
    };
    ensure_served(&profile, &models, &selected)?;
    finish_local(
        app_data,
        store,
        profile,
        &api_base,
        selected,
        models,
        transport,
        credentials,
    )
}

fn probe_outcome(profile: &catalog::LocalProfile, models: Vec<LocalModel>) -> ConnectOutcome {
    ConnectOutcome {
        provider: profile.id.to_string(),
        model: None,
        kind: profile.kind.as_str().to_string(),
        key_ref: None,
        local: true,
        running: true,
        models,
        test_run: None,
    }
}

fn ensure_served(
    profile: &catalog::LocalProfile,
    models: &[LocalModel],
    selected: &str,
) -> Result<(), SetupError> {
    if models.iter().any(|item| item.id == selected) {
        return Ok(());
    }
    let served: Vec<&str> = models.iter().map(|item| item.id.as_str()).collect();
    Err(SetupError::invalid(
        "local_model_missing",
        format!(
            "{} does not serve {selected}; served: {}",
            profile.display_name,
            served.join(", ")
        ),
    ))
}

#[allow(clippy::too_many_arguments)]
fn finish_local(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::LocalProfile,
    api_base: &str,
    selected: String,
    models: Vec<LocalModel>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<ConnectOutcome, SetupError> {
    let fetch = local_fetch(&profile, api_base, &selected);
    fetch_provider(app_data, fetch, transport.as_ref(), credentials.as_ref())
        .map_err(|error| SetupError::unavailable("local_unavailable", error))?;
    upsert_router(app_data, profile.id, &selected, Tier::Local)?;
    let test_run = connection_test(app_data, store, transport, credentials, "")?;
    write_connected_marker(
        app_data,
        profile.id,
        &selected,
        profile.kind.as_str(),
        &test_run,
    )?;
    Ok(ConnectOutcome {
        provider: profile.id.to_string(),
        model: Some(selected),
        kind: profile.kind.as_str().to_string(),
        key_ref: None,
        local: true,
        running: true,
        models,
        test_run: Some(test_run),
    })
}

fn validate_key(raw: &str) -> Result<String, SetupError> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(SetupError::invalid(
            "invalid_key",
            "a provider key is required",
        ));
    }
    if key.len() > 4096 {
        return Err(SetupError::invalid(
            "invalid_key",
            "the provider key is longer than 4096 characters",
        ));
    }
    if key
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(SetupError::invalid(
            "invalid_key",
            "the provider key contains whitespace or control characters",
        ));
    }
    Ok(key.to_string())
}

/// The named model, or the one Hutch suggests for this provider.
fn hosted_model(
    profile: catalog::HostedProfile,
    key_ref: &str,
    model: Option<&str>,
    key: &str,
    transport: &dyn HttpTransport,
) -> Result<String, SetupError> {
    if let Some(named) = model.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(named.to_string());
    }
    let info = ProviderInfo {
        id: profile.id.to_string(),
        kind: profile.kind,
        display_name: profile.display_name.to_string(),
        api_base: profile.api_base.to_string(),
        auth: ProviderAuth {
            method: AuthMethod::ApiKey,
            credential_ref: key_ref.to_string(),
        },
    };
    metadata::directory::default_model(&info, profile, key, transport)
        .map_err(|error| provider_failure(error, key))
}

fn hosted_fetch(profile: &catalog::HostedProfile, key_ref: &str, model: &str) -> FetchOptions {
    FetchOptions {
        provider_id: profile.id.to_string(),
        kind: Some(profile.kind),
        display_name: Some(profile.display_name.to_string()),
        api_base: Some(profile.api_base.to_string()),
        auth_method: Some(AuthMethod::ApiKey),
        credential_ref: Some(key_ref.to_string()),
        models: vec![ModelSpec {
            id: model.to_string(),
            tier: Tier::Balanced,
        }],
        sort: None,
    }
}

fn local_fetch(profile: &catalog::LocalProfile, api_base: &str, model: &str) -> FetchOptions {
    FetchOptions {
        provider_id: profile.id.to_string(),
        kind: Some(profile.kind),
        display_name: Some(profile.display_name.to_string()),
        api_base: Some(api_base.to_string()),
        auth_method: Some(AuthMethod::None),
        credential_ref: Some(catalog::local_credential_ref()),
        models: vec![ModelSpec {
            id: model.to_string(),
            tier: Tier::Local,
        }],
        sort: None,
    }
}

fn local_info(profile: &catalog::LocalProfile, api_base: &str) -> ProviderInfo {
    ProviderInfo {
        id: profile.id.to_string(),
        kind: profile.kind,
        display_name: profile.display_name.to_string(),
        api_base: api_base.to_string(),
        auth: ProviderAuth {
            method: AuthMethod::None,
            credential_ref: catalog::local_credential_ref(),
        },
    }
}

fn restore_key(credentials: &dyn CredentialStore, key_ref: &str, previous: Option<&str>) {
    match previous {
        Some(value) => {
            let _ = credentials.provider_key_store(key_ref, value);
        }
        None => {
            let _ = credentials.provider_key_remove(key_ref);
        }
    }
}

pub(super) fn provider_failure(error: String, key: &str) -> SetupError {
    let message = super::redact(&error, key);
    if message.starts_with("provider returned HTTP") {
        SetupError::unavailable("provider_rejected", message)
    } else {
        SetupError::unavailable("provider_metadata_unavailable", message)
    }
}

fn local_failure(profile: &catalog::LocalProfile, api_base: &str, error: String) -> SetupError {
    let unreachable = [
        "cannot connect",
        "cannot resolve",
        "no address for",
        "curl failed",
        "cannot run curl",
    ]
    .iter()
    .any(|needle| error.contains(needle));
    if unreachable {
        SetupError::unavailable(
            "local_not_running",
            format!(
                "No {} server answered at {api_base}; start {} and retry ({error})",
                profile.display_name, profile.display_name
            ),
        )
    } else {
        SetupError::unavailable("local_unavailable", error)
    }
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
