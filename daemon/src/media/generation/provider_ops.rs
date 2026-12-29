//! Media provider routes owned by the media service: directory, selection,
//! account keys, connection checks, endpoints and account management.

use crate::json::Json;
use crate::media::generation::adapters::{self, AdapterContext};
use crate::media::generation::context;
use crate::media::providers::{self, MediaQuery, VerificationMethod, selection, view};
use crate::media::{MediaService, RouteError};
use crate::provider::auth;
use crate::provider::credentials::CredentialStore;
use crate::provider::{SystemCredentials, SystemHttp};

fn bad_request(code: &str, message: impl Into<String>) -> RouteError {
    (400, code.to_string(), message.into())
}

fn reject_fields(body: &Json, allowed: &[&str]) -> Result<(), RouteError> {
    let entries = body
        .as_object()
        .ok_or_else(|| bad_request("invalid_request", "request body must be an object"))?;
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(bad_request("invalid_field", format!("unknown field {key}")));
        }
    }
    Ok(())
}

impl MediaService {
    pub(crate) fn media_providers_list(&self, query: &MediaQuery) -> Result<Json, RouteError> {
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        view::list(&self.app_data, query, &credentials)
            .map_err(|error| (502, "media_catalog_unavailable".to_string(), error))
    }

    pub(crate) fn media_provider_detail(&self, provider_id: &str) -> Result<Json, RouteError> {
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        view::detail(&self.app_data, provider_id, &credentials).map_err(|error| {
            if error.starts_with("unknown media provider") {
                (404, "media_provider_not_found".to_string(), error)
            } else {
                (502, "media_catalog_unavailable".to_string(), error)
            }
        })
    }

    pub(crate) fn save_media_selection(&self, body: &Json) -> Result<Json, RouteError> {
        selection::save_selection(&self.app_data, body).map_err(|error| {
            let status = if error.contains("unknown") || error.contains("does not support") {
                400
            } else {
                502
            };
            (status, "invalid_media_selection".to_string(), error)
        })?;
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        view::list(&self.app_data, &MediaQuery::default(), &credentials)
            .map_err(|error| (502, "media_catalog_unavailable".to_string(), error))
    }

    fn provider_or_404(
        &self,
        provider_id: &str,
    ) -> Result<&'static providers::MediaProvider, RouteError> {
        providers::find(provider_id).ok_or_else(|| {
            (
                404,
                "media_provider_not_found".to_string(),
                format!("unknown media provider {provider_id}"),
            )
        })
    }

    fn perform_adapter_check(
        &self,
        provider: &'static providers::MediaProvider,
        account_id: &str,
        api_key: String,
        base_url: String,
    ) -> Result<Json, RouteError> {
        let adapter = adapters::adapter_for(provider.id).ok_or_else(|| {
            (
                501,
                "media_adapter_missing".to_string(),
                format!("{} has no wired adapter", provider.display_name),
            )
        })?;
        let transport = SystemHttp;
        let ctx = AdapterContext {
            provider,
            base_url,
            api_key,
            transport: &transport,
            max_download_bytes: 64 * 1024 * 1024,
        };
        match adapter.check(&ctx) {
            Ok(detail) => {
                let entry = selection::record_verified(
                    &self.app_data,
                    provider.id,
                    account_id,
                    provider.verification.as_str(),
                    detail.clone(),
                )
                .map_err(|error| (500, "verification_store_failed".to_string(), error))?;
                Ok(Json::object(vec![
                    ("verified", Json::from(true)),
                    ("method", Json::string(provider.verification.as_str())),
                    ("detail", detail),
                    ("verification", entry),
                ]))
            }
            Err(error) => {
                let _ = selection::clear_verified(&self.app_data, provider.id, account_id);
                Err(error.to_route())
            }
        }
    }

    fn run_adapter_check(
        &self,
        provider: &'static providers::MediaProvider,
        account_id: Option<&str>,
    ) -> Result<(String, Json), RouteError> {
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        let (account_id, api_key, base_url) =
            context::resolve_for_check(&self.app_data, provider, account_id, &credentials)
                .map_err(|error| error.to_route())?;
        let result = self.perform_adapter_check(provider, &account_id, api_key, base_url)?;
        Ok((account_id, result))
    }

    pub(crate) fn check_media_provider(
        &self,
        provider_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        let provider = self.provider_or_404(provider_id)?;
        reject_fields(body, &["account_id"])?;
        let account_id = body
            .get("account_id")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let (account_id, result) = self.run_adapter_check(provider, account_id)?;
        Ok(Json::object(vec![
            ("provider", Json::string(provider.id)),
            ("account_id", Json::string(account_id)),
            ("result", result),
            ("provider_detail", self.media_provider_detail(provider.id)?),
        ]))
    }

    pub(crate) fn store_media_provider_key(
        &self,
        provider_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        let provider = self.provider_or_404(provider_id)?;
        if !provider.requires_key() {
            return Err(bad_request(
                "key_not_applicable",
                format!(
                    "{} has no API-key route; configure its local endpoint instead",
                    provider.display_name
                ),
            ));
        }
        let submission = parse_key_submission(body)?;
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        let credential_ref = auth::account_credential_ref(provider.id, &submission.account_id);
        let existing_secret = credentials.provider_key_resolve(&credential_ref).ok();
        credentials
            .provider_key_store(&credential_ref, &submission.key)
            .map_err(|error| (400, "credential_store_failed".to_string(), error))?;
        if provider.verification == VerificationMethod::BillableSmokeRequired {
            return self.record_unverified_key(provider, &submission, &credential_ref);
        }
        let base_url = adapters::base_url_for(
            provider,
            selection::endpoint_for(&self.app_data, provider.id).as_deref(),
        )
        .map_err(|error| error.to_route())?;
        match self.perform_adapter_check(
            provider,
            &submission.account_id,
            submission.key.clone(),
            base_url,
        ) {
            Ok(result) => self.record_verified_key(provider, &submission, &credential_ref, result),
            Err(error) => {
                restore_secret(&credentials, &credential_ref, existing_secret);
                let (status, code, message) = error;
                let note = " The previous key was restored or the new key was not stored.";
                Err((status, code, format!("{message}.{note}")))
            }
        }
    }

    fn record_unverified_key(
        &self,
        provider: &'static providers::MediaProvider,
        submission: &KeySubmission,
        credential_ref: &str,
    ) -> Result<Json, RouteError> {
        let profile = auth::record_connected_account(
            &self.app_data,
            provider.id,
            Some(&submission.account_id),
            submission.label.as_deref(),
            auth::AuthKind::ApiKey,
            credential_ref,
            None,
            None,
        )
        .map_err(|error| (500, "account_store_failed".to_string(), error))?;
        Ok(Json::object(vec![
            ("provider", Json::string(provider.id)),
            ("account_id", Json::string(&profile.id)),
            ("verified", Json::from(false)),
            ("verification_required", Json::from(true)),
            (
                "message",
                Json::string(context::verification_hint(provider, &profile.id)),
            ),
            ("provider_detail", self.media_provider_detail(provider.id)?),
        ]))
    }

    fn record_verified_key(
        &self,
        provider: &'static providers::MediaProvider,
        submission: &KeySubmission,
        credential_ref: &str,
        result: Json,
    ) -> Result<Json, RouteError> {
        let profile = auth::record_connected_account(
            &self.app_data,
            provider.id,
            Some(&submission.account_id),
            submission.label.as_deref(),
            auth::AuthKind::ApiKey,
            credential_ref,
            None,
            None,
        )
        .map_err(|error| (500, "account_store_failed".to_string(), error))?;
        Ok(Json::object(vec![
            ("provider", Json::string(provider.id)),
            ("account_id", Json::string(&profile.id)),
            ("verified", Json::from(true)),
            ("result", result),
            ("provider_detail", self.media_provider_detail(provider.id)?),
        ]))
    }

    pub(crate) fn set_media_provider_endpoint(
        &self,
        provider_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        let provider = self.provider_or_404(provider_id)?;
        if provider.endpoint_policy == providers::EndpointPolicyKind::Fixed {
            return Err(bad_request(
                "endpoint_fixed",
                format!("{} uses a fixed provider endpoint", provider.display_name),
            ));
        }
        reject_fields(body, &["base_url"])?;
        let raw = body
            .get("base_url")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| bad_request("invalid_field", "base_url is required"))?;
        let validated =
            adapters::base_url_for(provider, Some(raw)).map_err(|error| error.to_route())?;
        selection::set_endpoint(&self.app_data, provider.id, &validated)
            .map_err(|error| (500, "endpoint_store_failed".to_string(), error))?;
        let _ = selection::clear_verified(&self.app_data, provider.id, "local");
        Ok(Json::object(vec![
            ("provider", Json::string(provider.id)),
            ("base_url", Json::string(validated)),
            ("verified", Json::from(false)),
            ("provider_detail", self.media_provider_detail(provider.id)?),
        ]))
    }

    pub(crate) fn select_media_account(
        &self,
        provider_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        let provider = self.provider_or_404(provider_id)?;
        reject_fields(body, &["account_id"])?;
        let account_id = body
            .get("account_id")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| bad_request("invalid_field", "account_id is required"))?;
        auth::select_account(&self.app_data, provider.id, account_id)
            .map_err(|error| (404, "account_not_found".to_string(), error))?;
        self.media_provider_detail(provider.id)
    }

    pub(crate) fn remove_media_account(
        &self,
        provider_id: &str,
        account_id: &str,
    ) -> Result<Json, RouteError> {
        let provider = self.provider_or_404(provider_id)?;
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        let removed = auth::remove_account(&self.app_data, provider.id, account_id, &credentials)
            .map_err(|error| (404, "account_not_found".to_string(), error))?;
        let _ = selection::clear_verified(&self.app_data, provider.id, account_id);
        Ok(Json::object(vec![
            ("removed", Json::from(true)),
            ("credential_removed", Json::from(removed.credential_removed)),
            ("credential_shared", Json::from(removed.credential_shared)),
            ("provider", Json::string(provider.id)),
            ("account_id", Json::string(account_id)),
            ("provider_detail", self.media_provider_detail(provider.id)?),
        ]))
    }
}

struct KeySubmission {
    key: String,
    account_id: String,
    label: Option<String>,
}

fn parse_key_submission(body: &Json) -> Result<KeySubmission, RouteError> {
    reject_fields(body, &["key", "account_id", "label"])?;
    let key = body
        .get("key")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| bad_request("invalid_field", "key is required"))?;
    if key.len() > 4096 || key.chars().any(|ch| ch.is_control()) {
        return Err(bad_request("invalid_field", "key is malformed or too long"));
    }
    let account_id = body
        .get("account_id")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("default")
        .to_string();
    auth::validate_account_id(&account_id)
        .map_err(|error| bad_request("invalid_account_id", error))?;
    let label = body
        .get("label")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if let Some(label) = &label
        && (label.chars().count() > 80 || label.chars().any(|ch| ch.is_control()))
    {
        return Err(bad_request(
            "invalid_field",
            "label is malformed or too long",
        ));
    }
    Ok(KeySubmission {
        key: key.to_string(),
        account_id,
        label,
    })
}

fn restore_secret(credentials: &SystemCredentials, credential_ref: &str, previous: Option<String>) {
    match previous {
        Some(secret) => {
            let _ = credentials.provider_key_store(credential_ref, &secret);
        }
        None => {
            let _ = credentials.provider_key_remove(credential_ref);
        }
    }
}
