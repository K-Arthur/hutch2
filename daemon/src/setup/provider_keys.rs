use std::path::Path;
use std::sync::Arc;

use crate::bots::config::MAIN_BOT_ID;
use crate::json::Json;
use crate::provider::types::*;
use crate::provider::{CredentialStore, ModelSpec, ProviderInfo, metadata};
use crate::store::Store;
use crate::subscription::config::Deps;

use super::provider::{ConnectOutcome, provider_failure};
use super::router::connection_test;
use super::{SetupError, catalog};

/// Validate a configured provider's stored key against the live provider
/// (without a chat call unless `run_test` is true) and report the result.
pub fn check_provider(
    app_data: &Path,
    store: Arc<Store>,
    provider_id: &str,
    model: Option<&str>,
    run_test: bool,
    deps: &Deps,
) -> Result<Json, SetupError> {
    let path = crate::provider::provider_path(app_data, provider_id);
    if !path.exists() {
        return Err(SetupError::new(
            "provider_not_connected",
            404,
            format!("provider {provider_id} is not configured; add a key first"),
        ));
    }
    let record = crate::provider::load_provider_file(&path)
        .map_err(|error| SetupError::unavailable("provider_config_unavailable", error))?;
    let selected = selected_model(app_data, provider_id, &record, model)?;
    let secret = stored_secret(&record.provider, provider_id, deps.credentials.as_ref())?;
    if !run_test {
        let tier = record
            .model(&selected)
            .map(|item| item.tier)
            .unwrap_or(Tier::Balanced);
        let specs = vec![ModelSpec {
            id: selected.clone(),
            tier,
        }];
        metadata::fetch_models(
            &record.provider,
            &specs,
            deps.transport.as_ref(),
            deps.credentials.as_ref(),
        )
        .map_err(|error| provider_failure(error, secret.as_deref().unwrap_or("")))?;
    }
    let test = match run_test {
        true => Some(connection_test(
            app_data,
            store,
            Arc::clone(&deps.transport),
            Arc::clone(&deps.credentials),
            secret.as_deref().unwrap_or(""),
        )?),
        false => None,
    };
    Ok(Json::object(vec![
        ("provider", Json::string(provider_id)),
        ("model", Json::string(&selected)),
        (
            "key_ref",
            Json::string(&record.provider.auth.credential_ref),
        ),
        ("key_present", Json::Bool(true)),
        ("tested", Json::Bool(run_test)),
        ("test", test.unwrap_or(Json::Null)),
    ]))
}

fn selected_model(
    app_data: &Path,
    provider_id: &str,
    record: &ProviderRecord,
    requested: Option<&str>,
) -> Result<String, SetupError> {
    if let Some(model) = requested.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(model.to_string());
    }
    if crate::provider::router_path(app_data).exists() {
        let router = crate::provider::load_router_config(app_data)
            .map_err(|error| SetupError::unavailable("router_config_unavailable", error))?;
        if let Some(choice) = router.bots.get(MAIN_BOT_ID)
            && choice.provider.as_deref() == Some(provider_id)
            && let Some(model) = choice.model.as_deref()
            && !model.trim().is_empty()
        {
            return Ok(model.to_string());
        }
    }
    record
        .models
        .first()
        .map(|model| model.id.clone())
        .ok_or_else(|| {
            SetupError::invalid(
                "no_model",
                format!("provider {provider_id} has no configured model; pass a model"),
            )
        })
}

fn stored_secret(
    provider: &ProviderInfo,
    provider_id: &str,
    credentials: &dyn CredentialStore,
) -> Result<Option<String>, SetupError> {
    if provider.auth.method == AuthMethod::None {
        return Ok(None);
    }
    credentials
        .provider_key_resolve(&provider.auth.credential_ref)
        .map(Some)
        .map_err(|error| {
            SetupError::new(
                "key_missing",
                401,
                format!(
                    "no usable API key is stored for {provider_id}: {error}. Add or replace it with POST /v1/setup/provider/key or `hutch-daemon setup connect-key --provider {provider_id}`"
                ),
            )
        })
}

/// Remove a provider key or plan login and clear the shared connected marker.
pub fn disconnect_provider(
    app_data: &Path,
    provider_id: &str,
    deps: &Deps,
) -> Result<Json, SetupError> {
    if let Some(plan) = crate::subscription::plan_key::provider(provider_id) {
        let removed = crate::subscription::plan_key::disconnect(app_data, deps, &plan)?;
        clear_connected_marker(app_data, provider_id)?;
        return Ok(Json::object(vec![
            ("removed", Json::Bool(removed)),
            ("provider", Json::string(provider_id)),
            (
                "key_ref",
                Json::string(crate::subscription::plan_key::credential_ref(&plan)),
            ),
        ]));
    }
    let profile = catalog::hosted(provider_id)?;
    let key_ref = catalog::credential_ref(&profile);
    let removed = deps
        .credentials
        .provider_key_remove(&key_ref)
        .map_err(super::storage_error)?;
    clear_connected_marker(app_data, provider_id)?;
    Ok(Json::object(vec![
        ("removed", Json::Bool(removed)),
        ("provider", Json::string(provider_id)),
        ("key_ref", Json::string(key_ref)),
    ]))
}

pub fn clear_connected_marker(app_data: &Path, provider_id: &str) -> Result<(), SetupError> {
    super::state::update_marker(
        app_data,
        vec![
            ("provider", Json::string(provider_id)),
            ("model", Json::Null),
            ("test_run_id", Json::Null),
            ("connected_at", Json::Null),
            ("skipped_at", Json::Null),
            ("completed_at", Json::Null),
        ],
    )?;
    Ok(())
}

/// Connect a hosted provider profile through the plan-key check when the
/// profile id names a plan; otherwise connect it directly.
pub fn connect_setup_provider(
    app_data: &Path,
    deps: &Deps,
    profile: catalog::HostedProfile,
    raw_key: &str,
    model: Option<&str>,
    store: Arc<Store>,
) -> Result<ConnectOutcome, SetupError> {
    let Some(plan) = crate::subscription::plan_key::provider(profile.id) else {
        return super::provider::connect_hosted(
            app_data,
            store,
            profile,
            raw_key,
            model,
            Arc::clone(&deps.transport),
            Arc::clone(&deps.credentials),
        );
    };
    let (key, _) = crate::subscription::plan_key::verify(deps, &plan, raw_key)?;
    let outcome = super::provider::connect_hosted(
        app_data,
        store,
        profile,
        &key,
        model,
        Arc::clone(&deps.transport),
        Arc::clone(&deps.credentials),
    )?;
    if let Err(error) = crate::subscription::plan_key::keep(app_data, deps, &plan, &key) {
        if let Err(cleanup) = deps
            .credentials
            .provider_key_remove(&crate::subscription::plan_key::credential_ref(&plan))
        {
            eprintln!("hutch setup: cannot roll back the stored plan key: {cleanup}");
        }
        if let Err(cleanup) = clear_connected_marker(app_data, profile.id) {
            eprintln!(
                "hutch setup: cannot clear the connected marker during rollback: {cleanup:?}"
            );
        }
        return Err(error);
    }
    Ok(outcome)
}
