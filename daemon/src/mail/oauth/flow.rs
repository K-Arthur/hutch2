//! The browser callback thread, token exchange and identity lookup.

use std::net::TcpListener;
use std::sync::Arc;

use crate::json::{self, Json};
use crate::oauth::listener::{self, Stop};
use crate::provider::{HttpRequest, HttpTransport};

use super::super::accounts;
use super::super::apps::AppCredentials;
use super::super::credentials::{self, OAuthTokens};
use super::super::profile::{self, OAuthProfile};
use super::super::service::MailService;
use super::super::types::{MailError, MailResult, ProviderKind};
use super::super::util;
use super::{Attempt, Phase};

pub(super) struct Flow {
    pub service: Arc<MailService>,
    pub attempt: Arc<Attempt>,
    pub listener: TcpListener,
    pub state: String,
    pub verifier: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub account_id: String,
    pub provider: ProviderKind,
    pub app: AppCredentials,
}

pub(super) fn start_options(body: &Json) -> MailResult<bool> {
    util::reject_unknown(body, &["include_modify", "include_write"], "OAuth start")?;
    let modify = util::optional_bool(body, "include_modify", "OAuth start")?.unwrap_or(false);
    let write = util::optional_bool(body, "include_write", "OAuth start")?.unwrap_or(false);
    Ok(modify || write)
}

pub(super) fn authorize_url(
    profile: &OAuthProfile,
    app: &AppCredentials,
    scopes: &[String],
    redirect_uri: &str,
    state: &str,
    challenge: &str,
    hint: Option<&str>,
) -> String {
    let mut pairs: Vec<(&str, String)> = vec![
        ("client_id", app.client_id.clone()),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".to_string()),
        ("scope", scopes.join(" ")),
        ("state", state.to_string()),
        ("code_challenge", challenge.to_string()),
        ("code_challenge_method", "S256".to_string()),
    ];
    for (key, value) in profile.extra {
        pairs.push((key, (*value).to_string()));
    }
    if let Some(email) = hint {
        pairs.push(("login_hint", email.to_string()));
    }
    let query = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", util::url_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{query}", profile.authorize_url)
}

impl Flow {
    pub(super) fn run(self) {
        let outcome = listener::wait_for_code(
            &self.listener,
            &self.state,
            self.attempt.deadline,
            &self.attempt.cancel,
        );
        let code = match outcome {
            Ok(code) => code,
            Err(Stop::Cancelled) => {
                self.attempt.set(Phase::Cancelled);
                emit_oauth(&self.service, &self.attempt, "cancelled");
                return;
            }
            Err(Stop::Expired) => {
                self.attempt.set(Phase::Expired);
                emit_oauth(&self.service, &self.attempt, "expired");
                return;
            }
            Err(stop) => {
                let error = stop_failure(stop, self.provider);
                self.finish_failure(error);
                return;
            }
        };
        self.attempt.set(Phase::Exchanging);
        emit_oauth(&self.service, &self.attempt, "exchanging");
        match self.exchange(&code) {
            Ok(tokens) => self.finish_success(tokens),
            Err(error) => self.finish_failure(error),
        }
    }

    fn exchange(&self, code: &str) -> MailResult<OAuthTokens> {
        let profile = profile::oauth_profile(self.provider).ok_or_else(|| {
            MailError::new(400, "invalid_provider", "provider does not use OAuth")
        })?;
        let mut pairs: Vec<(&str, &str)> = vec![
            ("client_id", &self.app.client_id),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri),
            ("code_verifier", &self.verifier),
        ];
        if let Some(secret) = &self.app.client_secret {
            pairs.push(("client_secret", secret));
        }
        let body = crate::subscription::encoding::form(&pairs);
        let (status, text) = post_form(&*self.service.transport, profile.token_url, &body)?;
        parse_token_response(status, &text, &self.scopes)
    }

    fn finish_success(&self, tokens: OAuthTokens) {
        let outcome = (|| -> MailResult<()> {
            credentials::store_tokens(&*self.service.credentials, &self.account_id, &tokens)?;
            let email = fetch_identity(&self.service, self.provider, &tokens.access_token);
            accounts::update_oauth_success(&self.service, &self.account_id, &tokens, email)?;
            accounts::promote_default_if_none(&self.service, &self.account_id);
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                self.attempt.set(Phase::Connected {
                    account_id: self.account_id.clone(),
                });
                emit_oauth(&self.service, &self.attempt, "connected");
            }
            Err(error) => self.finish_failure(error),
        }
    }

    fn finish_failure(&self, error: MailError) {
        let message = self.service.scrub_text(&error.message);
        self.attempt.set(Phase::Failed {
            code: error.code,
            message,
        });
        emit_oauth(&self.service, &self.attempt, "failed");
    }
}

pub(super) fn emit_oauth(service: &MailService, attempt: &Attempt, status: &str) {
    service.emit(
        "mail.oauth.state",
        Json::object(vec![
            ("attempt_id", Json::string(&attempt.id)),
            ("account_id", Json::string(&attempt.account_id)),
            ("status", Json::string(status)),
        ]),
    );
}

fn stop_failure(stop: Stop, provider: ProviderKind) -> MailError {
    match stop {
        Stop::Cancelled => MailError::new(409, "oauth_cancelled", "the sign-in was cancelled"),
        Stop::Expired => MailError::new(
            409,
            "oauth_expired",
            "the sign-in timed out after 10 minutes",
        ),
        Stop::Denied(reason) => MailError::new(
            403,
            "oauth_denied",
            format!("{} did not grant access: {}", provider.label(), reason),
        ),
        Stop::Unavailable(message) => MailError::new(502, "oauth_listener_failed", message),
    }
}

/// POST a form body and return the HTTP status and body; transport errors map
/// to a retryable provider error.
pub(super) fn post_form(
    transport: &dyn HttpTransport,
    url: &str,
    body: &str,
) -> MailResult<(u16, String)> {
    let request = HttpRequest {
        method: "POST".to_string(),
        url: url.to_string(),
        headers: vec![
            (
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Cache-Control".to_string(), "no-cache".to_string()),
        ],
        body: Some(body.to_string()),
    };
    transport
        .send(&request)
        .map(|response| (response.status, response.body))
        .map_err(|error| MailError::provider("provider_unavailable", error))
}

pub(super) fn parse_token_response(
    status: u16,
    body: &str,
    requested: &[String],
) -> MailResult<OAuthTokens> {
    let doc = json::parse(body).unwrap_or(Json::Null);
    if status != 200 {
        return Err(rejection(status, &doc));
    }
    parse_token_doc(&doc, requested)
}

fn rejection(status: u16, doc: &Json) -> MailError {
    let reason = ["error_description", "error", "error_message"]
        .iter()
        .find_map(|key| doc.get(key).and_then(Json::as_str))
        .unwrap_or("the provider refused the sign-in");
    let code = doc.get("error").and_then(Json::as_str).unwrap_or("");
    let mapped = match code {
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            "oauth_denied"
        }
        "invalid_client" | "unauthorized_client" => "oauth_app_rejected",
        _ => "oauth_rejected",
    };
    let http = if status >= 500 { 502 } else { 400 };
    let message: String = reason.chars().take(200).collect();
    MailError::new(
        http,
        mapped,
        format!("provider refused the sign-in (HTTP {status}): {message}"),
    )
}

pub(super) fn parse_token_doc(doc: &Json, requested: &[String]) -> MailResult<OAuthTokens> {
    let access_token = doc
        .get("access_token")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| MailError::new(502, "token_missing", "provider sent no access token"))?
        .to_string();
    let refresh_token = doc
        .get("refresh_token")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let expires_in = doc.get("expires_in").and_then(Json::as_u64).unwrap_or(3600);
    let expires_at = crate::time::add_seconds(&crate::time::now_rfc3339(), expires_in)
        .unwrap_or_else(crate::time::now_rfc3339);
    let scope_text = doc.get("scope").and_then(Json::as_str).unwrap_or("");
    let scopes = if scope_text.trim().is_empty() {
        requested.to_vec()
    } else {
        profile::split_scopes(scope_text)
    };
    Ok(OAuthTokens {
        access_token,
        refresh_token,
        expires_at,
        scopes,
    })
}

fn fetch_identity(
    service: &MailService,
    provider: ProviderKind,
    access_token: &str,
) -> Option<String> {
    let url = match provider {
        ProviderKind::Gmail => "https://gmail.googleapis.com/gmail/v1/users/me/profile",
        ProviderKind::Microsoft365 => {
            "https://graph.microsoft.com/v1.0/me?$select=mail,userPrincipalName"
        }
        ProviderKind::ImapSmtp => return None,
    };
    let request = HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: vec![(
            "Authorization".to_string(),
            format!("Bearer {access_token}"),
        )],
        body: None,
    };
    let response = service.transport.send(&request).ok()?;
    if response.status != 200 {
        return None;
    }
    let doc = json::parse(&response.body).ok()?;
    match provider {
        ProviderKind::Gmail => doc
            .get("emailAddress")
            .and_then(Json::as_str)
            .map(str::to_ascii_lowercase),
        ProviderKind::Microsoft365 => doc
            .get("mail")
            .and_then(Json::as_str)
            .or_else(|| doc.get("userPrincipalName").and_then(Json::as_str))
            .map(str::to_ascii_lowercase),
        ProviderKind::ImapSmtp => None,
    }
}
