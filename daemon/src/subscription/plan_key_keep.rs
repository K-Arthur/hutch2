//! Plan-key persistence and account-profile metadata recording.

use std::path::Path;

use crate::json::Json;
use crate::setup::SetupError;
use crate::subscription::config::Deps;
use crate::subscription::store;

use super::{PlanProvider, credential_ref, save_record};

/// Stores a validated plan key and records the connection.
pub fn keep(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
    key: &str,
) -> Result<(), SetupError> {
    keep_at(
        app_data,
        deps,
        provider,
        key,
        &credential_ref(provider),
        None,
        None,
    )
}

/// Stores a plan key at an account-scoped slot and records metadata only.
#[allow(clippy::too_many_arguments)]
pub fn keep_at(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
    key: &str,
    reference: &str,
    account_id: Option<&str>,
    label: Option<&str>,
) -> Result<(), SetupError> {
    if let Some(id) = account_id {
        crate::provider::auth::validate_account_id(id)
            .map_err(|error| SetupError::invalid("invalid_account_id", error))?;
    }
    deps.credentials
        .plan_key_store(reference, key)
        .map_err(crate::setup::storage_error)?;
    let record = Json::object(vec![
        ("provider", Json::string(provider.id)),
        ("method", Json::string("plan_key")),
        ("key_ref", Json::string(reference)),
        ("connected_at", Json::from(store::now())),
    ]);
    save_record(app_data, provider, &record)?;
    crate::provider::auth::record_connected_account(
        app_data,
        provider.id,
        account_id,
        label,
        crate::provider::auth::AuthKind::PlanKey,
        reference,
        None,
        None,
    )
    .map_err(|error| SetupError::unavailable("account_store_unavailable", error))?;
    Ok(())
}
