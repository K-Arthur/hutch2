//! Provider/account resolution and pre-submission policy checks for media
//! generation: credentials stay behind the allowlisted store, and only a
//! verified account can run a billable job.

use std::sync::Arc;

use hutch_policy::ActionClass;

use crate::media::MediaService;
use crate::media::generation::adapters::{self, AdapterContext};
use crate::media::generation::error::GenError;
use crate::media::generation::types::GenerationRequest;
use crate::media::providers::selection;
use crate::media::providers::{self, MediaProvider, VerificationMethod};
use crate::provider::auth;
use crate::provider::credentials::CredentialStore;

pub struct ResolvedTarget {
    pub provider: &'static MediaProvider,
    pub account_id: String,
    pub api_key: String,
    pub base_url: String,
}

impl ResolvedTarget {
    pub fn context<'a>(
        &'a self,
        transport: &'a dyn crate::provider::http::HttpTransport,
        max_download_bytes: u64,
    ) -> AdapterContext<'a> {
        AdapterContext {
            provider: self.provider,
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone(),
            transport,
            max_download_bytes,
        }
    }
}

fn load_accounts(app_data: &std::path::Path) -> Result<auth::StoredAccounts, String> {
    let providers: Vec<_> = crate::provider::load_providers(app_data)?
        .values()
        .map(|record| record.provider.clone())
        .collect();
    auth::load_or_migrate(app_data, &providers)
}

fn provider_endpoint(
    app_data: &std::path::Path,
    provider: &'static MediaProvider,
) -> Result<String, GenError> {
    let configured = if provider.endpoint_policy == providers::EndpointPolicyKind::Fixed {
        None
    } else {
        selection::endpoint_for(app_data, provider.id)
    };
    adapters::base_url_for(provider, configured.as_deref())
}

fn optional_local_key(provider: &MediaProvider, credentials: &dyn CredentialStore) -> String {
    let reference = format!(
        "keychain:{}/{}",
        crate::setup::catalog::keychain_service(),
        provider.id
    );
    credentials
        .provider_key_resolve(&reference)
        .unwrap_or_default()
}

/// Resolve the provider, selected account, secret and endpoint for a job.
pub fn resolve_for_request(
    app_data: &std::path::Path,
    request: &GenerationRequest,
    credentials: &dyn CredentialStore,
) -> Result<ResolvedTarget, GenError> {
    let provider = providers::find(&request.provider).ok_or_else(|| {
        GenError::invalid(
            "unknown_media_provider",
            format!("unknown media provider {}", request.provider),
        )
    })?;
    let base_url = provider_endpoint(app_data, provider)?;
    if !provider.requires_key() {
        return local_target(app_data, provider, base_url, credentials);
    }
    let stored = load_accounts(app_data)
        .map_err(|error| GenError::new(500, "account_store_unavailable", error))?;
    let profile = select_profile(&stored, provider, request.account_id.as_deref())?;
    if selection::verification_for(app_data, provider.id, &profile.id).is_none() {
        return Err(GenError::new(
            409,
            "provider_not_verified",
            verification_hint(provider, &profile.id),
        ));
    }
    let api_key = resolve_profile_key(&profile, provider, credentials)?;
    Ok(ResolvedTarget {
        provider,
        account_id: profile.id,
        api_key,
        base_url,
    })
}

fn local_target(
    app_data: &std::path::Path,
    provider: &'static MediaProvider,
    base_url: String,
    credentials: &dyn CredentialStore,
) -> Result<ResolvedTarget, GenError> {
    if selection::verification_for(app_data, provider.id, "local").is_none() {
        return Err(GenError::new(
            409,
            "provider_not_verified",
            format!(
                "{} is not verified yet; run the connection check first",
                provider.display_name
            ),
        ));
    }
    Ok(ResolvedTarget {
        provider,
        account_id: "local".to_string(),
        api_key: optional_local_key(provider, credentials),
        base_url,
    })
}

fn select_profile(
    stored: &auth::StoredAccounts,
    provider: &'static MediaProvider,
    account_id: Option<&str>,
) -> Result<auth::AccountProfile, GenError> {
    let profile = match account_id {
        Some(id) => stored
            .accounts_for(provider.id)
            .into_iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or_else(|| {
                GenError::new(
                    404,
                    "account_not_found",
                    format!("{} has no account {id}", provider.display_name),
                )
            })?,
        None => stored
            .selected_for(provider.id)
            .map_err(|error| GenError::new(409, "account_ambiguous", error))?
            .cloned()
            .ok_or_else(|| {
                GenError::new(
                    401,
                    "provider_not_connected",
                    format!(
                        "{} has no connected account; add an API key first",
                        provider.display_name
                    ),
                )
            })?,
    };
    auth::ensure_not_expired(&profile, auth::now_seconds())
        .map_err(|error| GenError::auth("credential_expired", error))?;
    Ok(profile)
}

fn resolve_profile_key(
    profile: &auth::AccountProfile,
    provider: &MediaProvider,
    credentials: &dyn CredentialStore,
) -> Result<String, GenError> {
    auth::resolve_account_api_secret(profile, credentials)
        .map_err(|error| GenError::auth("provider_key_unavailable", error))?
        .ok_or_else(|| {
            GenError::auth(
                "provider_key_missing",
                format!(
                    "{} account {} has no API key value",
                    provider.display_name, profile.id
                ),
            )
        })
}

pub fn verification_hint(provider: &MediaProvider, account_id: &str) -> String {
    match provider.verification {
        VerificationMethod::ReadCheck => format!(
            "{} account {account_id} is not verified; run POST /v1/media/providers/{}/check first",
            provider.display_name, provider.id
        ),
        VerificationMethod::Probe => format!(
            "{} has not passed its local probe; run POST /v1/media/providers/{}/check first",
            provider.display_name, provider.id
        ),
        VerificationMethod::BillableSmokeRequired => format!(
            "{} has no verified read-only credential check; a billable smoke check must pass before generation is enabled",
            provider.display_name
        ),
    }
}

/// Resolve credentials for a connection check without requiring prior verification.
pub fn resolve_for_check(
    app_data: &std::path::Path,
    provider: &'static MediaProvider,
    account_id: Option<&str>,
    credentials: &dyn CredentialStore,
) -> Result<(String, String, String), GenError> {
    let base_url = provider_endpoint(app_data, provider)?;
    if !provider.requires_key() {
        return Ok((
            "local".to_string(),
            optional_local_key(provider, credentials),
            base_url,
        ));
    }
    let stored = load_accounts(app_data)
        .map_err(|error| GenError::new(500, "account_store_unavailable", error))?;
    let profile = match account_id {
        Some(id) => stored
            .accounts_for(provider.id)
            .into_iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or_else(|| GenError::new(404, "account_not_found", format!("no account {id}")))?,
        None => stored
            .selected_for(provider.id)
            .map_err(|error| GenError::new(409, "account_ambiguous", error))?
            .cloned()
            .ok_or_else(|| {
                GenError::new(
                    401,
                    "provider_not_connected",
                    format!("{} has no connected account", provider.display_name),
                )
            })?,
    };
    let api_key = auth::resolve_account_api_secret(&profile, credentials)
        .map_err(|error| GenError::auth("provider_key_unavailable", error))?
        .ok_or_else(|| GenError::auth("provider_key_missing", "account has no key value"))?;
    Ok((profile.id, api_key, base_url))
}

/// Fail-closed spend policy check before a paid provider is called.
pub fn enforce_billable_gate(
    service: &Arc<MediaService>,
    request: &GenerationRequest,
    provider: &MediaProvider,
) -> Result<(), GenError> {
    if !provider.requires_key() {
        return Ok(());
    }
    if !request.confirm_billable {
        return Err(GenError::new(
            409,
            "confirmation_required",
            "billable media generation requires confirm_billable: true after showing the provider's use of your account",
        ));
    }
    let policy = service.policy.files();
    if !policy.config.available {
        return Err(GenError::new(
            503,
            "policy_unavailable",
            "policy config is unavailable; refusing paid media generation",
        ));
    }
    if !policy.config.caps.any_for(ActionClass::Pay) {
        return Ok(());
    }
    Err(GenError::new(
        409,
        "spend_cap_unknown",
        "pay caps are configured but provider pricing is not verified; cannot pre-authorize an unknown-cost generation",
    ))
}
