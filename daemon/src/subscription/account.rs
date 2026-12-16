//! Using and ending a ChatGPT sign-in: a fresh access token on demand
//! (refreshing under one lock, because refresh tokens rotate and a second
//! concurrent refresh would be treated as reuse), sign-out with revocation,
//! and the status the setup routes report.

use std::path::Path;
use std::sync::Mutex;

use crate::json::Json;
use crate::setup::SetupError;

use super::config::{Deps, PLAN_SCOPE};
use super::oauth::{self, Failure};
use super::signin::{failure_error, validate_grant};
use super::store::{self, Record, TokenSet};

/// Refresh this long before the access token's stated expiry.
const REFRESH_MARGIN_SECONDS: u64 = 300;
const REVOKE_ATTEMPTS: usize = 3;

static REFRESH_LOCK: Mutex<()> = Mutex::new(());

pub struct Status {
    pub record: Record,
    pub signed_in: bool,
    pub expires_at: Option<u64>,
}

impl Status {
    pub fn plan_usage(&self) -> bool {
        self.signed_in && self.record.scopes.iter().any(|scope| scope == PLAN_SCOPE)
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("signed_in", Json::Bool(self.signed_in)),
            ("plan_usage", Json::Bool(self.plan_usage())),
            ("email", Json::from(self.record.email.clone())),
            ("scopes", scope_list(&self.record.scopes)),
            ("connected_at", Json::from(self.record.connected_at)),
            ("refreshed_at", Json::from(self.record.refreshed_at)),
            ("access_expires_at", Json::from(self.expires_at)),
            (
                "client_registered",
                Json::Bool(self.record.client_id.is_some()),
            ),
            ("signed_out_at", Json::from(self.record.signed_out_at)),
            (
                "signed_out_reason",
                Json::from(self.record.signed_out_reason.clone()),
            ),
        ])
    }
}

pub fn status(app_data: &Path, deps: &Deps) -> Result<Status, SetupError> {
    let record = store::load_record(app_data).map_err(record_error)?;
    let tokens = store::load_tokens(deps.credentials.as_ref()).map_err(keychain_error)?;
    Ok(Status {
        signed_in: tokens.is_some() && record.client_id.is_some(),
        expires_at: tokens.map(|tokens| tokens.expires_at),
        record,
    })
}

/// A usable access token, refreshed first when it is close to expiry.
pub fn access_token(app_data: &Path, deps: &Deps) -> Result<String, SetupError> {
    let _guard = REFRESH_LOCK
        .lock()
        .map_err(|_| SetupError::unavailable("refresh_unavailable", "refresh lock poisoned"))?;
    let tokens = store::load_tokens(deps.credentials.as_ref())
        .map_err(keychain_error)?
        .ok_or_else(not_signed_in)?;
    if tokens.expires_at > store::now() + REFRESH_MARGIN_SECONDS {
        return Ok(tokens.access_token);
    }
    refresh(app_data, deps, tokens).map(|tokens| tokens.access_token)
}

/// Refresh now, whatever the expiry says (used by the connection check).
pub fn force_refresh(app_data: &Path, deps: &Deps) -> Result<TokenSet, SetupError> {
    let _guard = REFRESH_LOCK
        .lock()
        .map_err(|_| SetupError::unavailable("refresh_unavailable", "refresh lock poisoned"))?;
    let tokens = store::load_tokens(deps.credentials.as_ref())
        .map_err(keychain_error)?
        .ok_or_else(not_signed_in)?;
    refresh(app_data, deps, tokens)
}

fn refresh(app_data: &Path, deps: &Deps, tokens: TokenSet) -> Result<TokenSet, SetupError> {
    let mut record = store::load_record(app_data).map_err(record_error)?;
    let client_id = record.client_id.clone().ok_or_else(not_signed_in)?;
    let grant = match oauth::refresh(
        deps.transport.as_ref(),
        &deps.endpoints,
        &client_id,
        &tokens.refresh_token,
    ) {
        Ok(grant) => grant,
        Err(Failure::SignInRequired(text)) => {
            end_locally(app_data, deps, &mut record, "refresh_rejected")?;
            return Err(SetupError::new("sign_in_required", 401, text));
        }
        Err(other) => return Err(failure_error(other)),
    };
    if grant.id_token.is_some() {
        let claims = validate_grant(deps, &client_id, &grant, None)?;
        if record
            .subject
            .as_deref()
            .is_some_and(|subject| subject != claims.subject)
        {
            end_locally(app_data, deps, &mut record, "identity_changed")?;
            return Err(SetupError::new(
                "sign_in_required",
                401,
                "the refreshed sign-in belongs to a different account; sign in again",
            ));
        }
    }
    let now = store::now();
    let scopes = grant.scopes.clone().unwrap_or(tokens.scopes);
    let updated = TokenSet {
        access_token: grant.access_token,
        refresh_token: grant.refresh_token.unwrap_or(tokens.refresh_token),
        id_token: grant.id_token.unwrap_or(tokens.id_token),
        token_type: grant.token_type,
        expires_at: now + grant.expires_in,
        scopes: scopes.clone(),
        saved_at: now,
    };
    store::save_tokens(deps.credentials.as_ref(), &updated).map_err(keychain_error)?;
    record.scopes = scopes;
    record.refreshed_at = Some(now);
    store::save_record(app_data, &record).map_err(record_error)?;
    Ok(updated)
}

pub struct SignOut {
    pub was_signed_in: bool,
    pub revoked: bool,
    pub revoke_error: Option<String>,
}

/// Revoke the refresh token at the provider, then forget the tokens here.
/// The issued client ID and host ID stay so the next sign-in reuses them.
/// Local tokens are cleared even when revocation fails; the result says so.
pub fn sign_out(app_data: &Path, deps: &Deps) -> Result<SignOut, SetupError> {
    let _guard = REFRESH_LOCK
        .lock()
        .map_err(|_| SetupError::unavailable("refresh_unavailable", "refresh lock poisoned"))?;
    let mut record = store::load_record(app_data).map_err(record_error)?;
    let Some(tokens) = store::load_tokens(deps.credentials.as_ref()).map_err(keychain_error)?
    else {
        return Ok(SignOut {
            was_signed_in: false,
            revoked: false,
            revoke_error: None,
        });
    };
    let revoke_error = match &record.client_id {
        Some(client_id) => revoke(deps, client_id, &tokens.refresh_token).err(),
        None => Some("no issued client ID is recorded, so nothing could be revoked".to_string()),
    };
    end_locally(app_data, deps, &mut record, "signed_out")?;
    Ok(SignOut {
        was_signed_in: true,
        revoked: revoke_error.is_none(),
        revoke_error,
    })
}

fn revoke(deps: &Deps, client_id: &str, refresh_token: &str) -> Result<(), String> {
    let discovery = oauth::discover(deps.transport.as_ref(), &deps.endpoints)
        .map_err(|failure| failure.message().to_string())?;
    let endpoint = discovery
        .revocation_endpoint
        .ok_or_else(|| "the provider publishes no revocation endpoint".to_string())?;
    let mut last = String::new();
    for _ in 0..REVOKE_ATTEMPTS {
        match oauth::revoke(deps.transport.as_ref(), &endpoint, client_id, refresh_token) {
            Ok(()) => return Ok(()),
            Err(Failure::Unavailable(text)) => last = text,
            Err(other) => return Err(other.message().to_string()),
        }
    }
    Err(last)
}

fn end_locally(
    app_data: &Path,
    deps: &Deps,
    record: &mut Record,
    reason: &str,
) -> Result<(), SetupError> {
    store::clear_tokens(deps.credentials.as_ref()).map_err(keychain_error)?;
    record.subject = None;
    record.email = None;
    record.scopes.clear();
    record.connected_at = None;
    record.refreshed_at = None;
    record.signed_out_at = Some(store::now());
    record.signed_out_reason = Some(reason.to_string());
    store::save_record(app_data, record).map_err(record_error)
}

fn scope_list(scopes: &[String]) -> Json {
    Json::Array(scopes.iter().map(Json::string).collect())
}

fn not_signed_in() -> SetupError {
    SetupError::new(
        "sign_in_required",
        401,
        "Hutch is not signed in to a ChatGPT account",
    )
}

fn record_error(error: String) -> SetupError {
    SetupError::unavailable("record_unavailable", error)
}

fn keychain_error(error: String) -> SetupError {
    SetupError::unavailable("keychain_unavailable", error)
}
