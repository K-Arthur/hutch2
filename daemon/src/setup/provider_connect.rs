use std::path::Path;
use std::sync::Arc;

use crate::json::Json;
use crate::provider::{CredentialStore, HttpTransport};
use crate::store::Store;

use super::provider::{
    ConnectOutcome, connect_hosted_run, hosted_model, restore_key, validate_key,
};
use super::router::write_connected_marker;
use super::{SetupError, catalog};

pub fn connect_hosted(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::HostedProfile,
    raw_key: &str,
    model: Option<&str>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
) -> Result<ConnectOutcome, SetupError> {
    connect_hosted_account(
        app_data,
        store,
        profile,
        raw_key,
        model,
        transport,
        credentials,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn connect_hosted_account(
    app_data: &Path,
    store: Arc<Store>,
    profile: catalog::HostedProfile,
    raw_key: &str,
    model: Option<&str>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
    account_id: Option<&str>,
    label: Option<&str>,
) -> Result<ConnectOutcome, SetupError> {
    let key = validate_key(raw_key)?;
    let account_id = account_id.map(str::trim).filter(|value| !value.is_empty());
    let key_ref = account_reference(profile, account_id)?;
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
    finish_account_connect(
        app_data,
        profile,
        account_id,
        label,
        &key_ref,
        &model,
        &test_run,
        credentials.as_ref(),
        previous.as_deref(),
    )?;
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

fn account_reference(
    profile: catalog::HostedProfile,
    account_id: Option<&str>,
) -> Result<String, SetupError> {
    if let Some(id) = account_id {
        crate::provider::auth::validate_account_id(id)
            .map_err(|error| SetupError::invalid("invalid_account_id", error))?;
        Ok(crate::provider::auth::account_credential_ref(
            profile.id, id,
        ))
    } else {
        Ok(catalog::credential_ref(&profile))
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_account_connect(
    app_data: &Path,
    profile: catalog::HostedProfile,
    account_id: Option<&str>,
    label: Option<&str>,
    key_ref: &str,
    model: &str,
    test_run: &Json,
    credentials: &dyn CredentialStore,
    previous: Option<&str>,
) -> Result<(), SetupError> {
    if let Err(error) =
        write_connected_marker(app_data, profile.id, model, profile.kind.as_str(), test_run)
    {
        restore_key(credentials, key_ref, previous);
        return Err(error);
    }
    if let Err(error) = crate::provider::auth::record_connected_account(
        app_data,
        profile.id,
        account_id,
        label,
        crate::provider::auth::AuthKind::ApiKey,
        key_ref,
        None,
        None,
    ) {
        restore_key(credentials, key_ref, previous);
        return Err(SetupError::unavailable("account_store_unavailable", error));
    }
    Ok(())
}
