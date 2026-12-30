//! One sign-in attempt: fresh state, nonce and PKCE values, the loopback
//! redirect, and the checks that run when the browser comes back. Nothing is
//! stored until the code exchange succeeds and the ID token validates.

use std::net::TcpListener;
use std::path::Path;

use crate::setup::SetupError;

use super::config::{self, AuthorizeParams, CALLBACK_PATH, DYNAMIC_CLIENT_ID, Deps};
use super::jwt::{self, Expected};
use super::oauth::{self, Failure, Grant};
use super::store::{self, Record, TokenSet};

#[derive(Clone, Debug)]
pub struct Pending {
    pub client_id: String,
    pub registering: bool,
    pub host_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub nonce: String,
    pub verifier: String,
    pub authorize_url: String,
    pub started_at: u64,
    pub expires_at: u64,
    /// The account a returning sign-in must come back as, if any.
    pub expected_subject: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Callback {
    pub state: Option<String>,
    pub code: Option<String>,
    pub error: Option<String>,
    pub client_id: Option<String>,
    pub scope: Option<String>,
}

pub fn begin(
    app_data: &Path,
    deps: &Deps,
    new_account: bool,
) -> Result<(Pending, TcpListener), SetupError> {
    let mut record = store::load_record(app_data).map_err(record_error)?;
    let host_id = host_id(app_data, &mut record)?;
    let reuse = record.client_id.clone().filter(|_| !new_account);
    let tokens = store::load_tokens(deps.credentials.as_ref()).ok().flatten();
    let listener = bind(deps.preferred_port)?;
    let port = listener
        .local_addr()
        .map_err(|error| SetupError::unavailable("callback_unavailable", error.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let value = |purpose: &str| deps.entropy.value(purpose).map_err(entropy_error);
    let (state, nonce, verifier) = (value("state")?, value("nonce")?, value("verifier")?);
    let challenge = config::pkce_challenge(&verifier);
    let id_hint = tokens
        .as_ref()
        .filter(|_| reuse.is_some())
        .map(|t| t.id_token.clone());
    let login_hint = record.email.clone().filter(|_| reuse.is_some());
    let client_id = reuse
        .clone()
        .unwrap_or_else(|| DYNAMIC_CLIENT_ID.to_string());
    let authorize_url = config::authorize_url(
        &deps.endpoints,
        &AuthorizeParams {
            client_id: &client_id,
            registering: reuse.is_none(),
            host_id: &host_id,
            redirect_uri: &redirect_uri,
            state: &state,
            nonce: &nonce,
            challenge: &challenge,
            id_token_hint: id_hint.as_deref(),
            login_hint: login_hint.as_deref(),
        },
    );
    let started_at = store::now();
    let pending = Pending {
        registering: reuse.is_none(),
        expected_subject: record.subject.clone().filter(|_| reuse.is_some()),
        client_id,
        host_id,
        redirect_uri,
        state,
        nonce,
        verifier,
        authorize_url,
        started_at,
        expires_at: started_at + config::ATTEMPT_TTL_SECONDS,
    };
    Ok((pending, listener))
}

/// The stable `ext_agent_host_id` for this install, created on first use.
fn host_id(app_data: &Path, record: &mut Record) -> Result<String, SetupError> {
    if let Some(id) = &record.host_id {
        return Ok(id.clone());
    }
    let id = config::new_host_id().map_err(entropy_error)?;
    record.host_id = Some(id.clone());
    store::save_record(app_data, record).map_err(record_error)?;
    Ok(id)
}

fn bind(preferred: u16) -> Result<TcpListener, SetupError> {
    TcpListener::bind(("127.0.0.1", preferred))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|error| {
            SetupError::unavailable(
                "callback_unavailable",
                format!("cannot open the loopback sign-in callback: {error}"),
            )
        })
}

/// Outcome of a callback that carried the right state.
pub fn complete(
    app_data: &Path,
    deps: &Deps,
    pending: &Pending,
    callback: &Callback,
) -> Result<Record, SetupError> {
    if callback.error.as_deref() == Some("access_denied") {
        return Err(SetupError::new(
            "sign_in_declined",
            403,
            "the sign-in was declined in the browser",
        ));
    }
    if let Some(error) = &callback.error {
        return Err(SetupError::new(
            "sign_in_failed",
            502,
            format!("the sign-in server returned {error}"),
        ));
    }
    let code = callback
        .code
        .as_deref()
        .filter(|code| !code.is_empty())
        .ok_or_else(|| SetupError::invalid("sign_in_failed", "the callback carried no code"))?;
    let client_id = issued_client(pending, callback)?;
    let grant = oauth::exchange_code(
        deps.transport.as_ref(),
        &deps.endpoints,
        &client_id,
        code,
        &pending.verifier,
        &pending.redirect_uri,
    )
    .map_err(failure_error)?;
    let claims = validate_grant(deps, &client_id, &grant, Some(&pending.nonce))?;
    if let Some(subject) = &pending.expected_subject
        && subject != &claims.subject
    {
        return Err(SetupError::conflict(
            "account_mismatch",
            "the browser signed in to a different ChatGPT account; sign out first or start a new-account sign-in",
        ));
    }
    let scopes = grant
        .scopes
        .clone()
        .or_else(|| callback.scope.as_deref().map(store::split_scopes))
        .unwrap_or_default();
    persist(app_data, deps, pending, &client_id, &grant, &claims, scopes)
}

fn issued_client(pending: &Pending, callback: &Callback) -> Result<String, SetupError> {
    let returned = callback.client_id.as_deref().filter(|id| !id.is_empty());
    if pending.registering {
        return returned
            .filter(|id| *id != DYNAMIC_CLIENT_ID)
            .map(str::to_string)
            .ok_or_else(|| {
                SetupError::new(
                    "registration_incomplete",
                    502,
                    "the first sign-in returned no issued client ID; start the sign-in again",
                )
            });
    }
    match returned {
        Some(id) if id != pending.client_id => Err(SetupError::new(
            "client_mismatch",
            502,
            "the sign-in returned a different client ID than Hutch registered",
        )),
        _ => Ok(pending.client_id.clone()),
    }
}

pub fn validate_grant(
    deps: &Deps,
    client_id: &str,
    grant: &Grant,
    nonce: Option<&str>,
) -> Result<jwt::IdClaims, SetupError> {
    let id_token = grant.id_token.as_deref().ok_or_else(|| {
        SetupError::new(
            "id_token_invalid",
            502,
            "the token response has no ID token",
        )
    })?;
    let discovery =
        oauth::discover(deps.transport.as_ref(), &deps.endpoints).map_err(failure_error)?;
    let keys = oauth::jwks(deps.transport.as_ref(), &discovery.jwks_uri).map_err(failure_error)?;
    jwt::validate(
        id_token,
        &keys,
        &Expected {
            issuer: &deps.endpoints.issuer,
            audience: client_id,
            nonce,
            now: i64::try_from(store::now()).unwrap_or(i64::MAX),
        },
    )
    .map_err(|error| SetupError::new("id_token_invalid", 502, error))
}

fn persist(
    app_data: &Path,
    deps: &Deps,
    pending: &Pending,
    client_id: &str,
    grant: &Grant,
    claims: &jwt::IdClaims,
    scopes: Vec<String>,
) -> Result<Record, SetupError> {
    let refresh_token = grant.refresh_token.clone().ok_or_else(|| {
        SetupError::new(
            "sign_in_failed",
            502,
            "the token response has no refresh token",
        )
    })?;
    let now = store::now();
    let tokens = TokenSet {
        access_token: grant.access_token.clone(),
        refresh_token,
        id_token: grant.id_token.clone().unwrap_or_default(),
        token_type: grant.token_type.clone(),
        expires_at: now + grant.expires_in,
        scopes: scopes.clone(),
        saved_at: now,
    };
    store::save_tokens(deps.credentials.as_ref(), &tokens).map_err(crate::setup::storage_error)?;
    let record = Record {
        client_id: Some(client_id.to_string()),
        host_id: Some(pending.host_id.clone()),
        issuer: Some(claims.issuer.clone()),
        subject: Some(claims.subject.clone()),
        email: claims.email.clone(),
        scopes,
        connected_at: Some(now),
        refreshed_at: None,
        signed_out_at: None,
        signed_out_reason: None,
    };
    store::save_record(app_data, &record).map_err(record_error)?;
    let profile = crate::provider::auth::record_connected_account(
        app_data,
        super::config::PROVIDER_ID,
        None,
        Some("ChatGPT"),
        crate::provider::auth::AuthKind::OAuth,
        &super::config::credential_ref(),
        claims.email.clone(),
        Some(tokens.expires_at),
    )
    .map_err(|error| SetupError::unavailable("account_store_unavailable", error))?;
    let _ = profile;
    Ok(record)
}

pub fn failure_error(failure: Failure) -> SetupError {
    match failure {
        Failure::SignInRequired(text) => SetupError::new("sign_in_required", 401, text),
        Failure::CodeRejected(text) => SetupError::new("authorization_expired", 400, text),
        Failure::Client(text) => SetupError::new("client_rejected", 502, text),
        Failure::Unavailable(text) => SetupError::unavailable("provider_unavailable", text),
        Failure::Invalid(text) => SetupError::unavailable("provider_rejected", text),
    }
}

fn record_error(error: String) -> SetupError {
    SetupError::unavailable("record_unavailable", error)
}

fn entropy_error(error: String) -> SetupError {
    SetupError::unavailable("entropy_unavailable", error)
}
