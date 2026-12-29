//! Browser OAuth for Gmail and Microsoft 365: loopback callback, PKCE S256,
//! one open attempt per account, a 10-minute deadline, and token refresh with
//! rotation persisted before the account record changes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::json::Json;

use super::accounts;
use super::apps;
use super::profile;
use super::service::MailService;
use super::types::{MailError, MailResult, ProviderKind};

mod flow;
mod refresh;

pub use refresh::ensure_tokens;

pub const TIMEOUT: Duration = Duration::from_secs(600);
const KEEP_FINISHED: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Pending,
    Exchanging,
    Connected { account_id: String },
    Failed { code: String, message: String },
    Cancelled,
    Expired,
}

impl Phase {
    fn name(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Exchanging => "exchanging",
            Self::Connected { .. } => "connected",
            Self::Failed { .. } => "failed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }

    pub(super) fn open(&self) -> bool {
        matches!(self, Self::Pending | Self::Exchanging)
    }
}

pub(super) struct Attempt {
    id: String,
    account_id: String,
    provider: ProviderKind,
    redirect_uri: String,
    authorize_url: String,
    deadline: Instant,
    expires_at: String,
    phase: Mutex<Phase>,
    cancel: AtomicBool,
}

impl Attempt {
    pub(super) fn phase(&self) -> Phase {
        self.phase
            .lock()
            .map(|phase| phase.clone())
            .unwrap_or(Phase::Cancelled)
    }

    pub(super) fn set(&self, next: Phase) {
        if let Ok(mut phase) = self.phase.lock() {
            *phase = next;
        }
    }

    fn view(&self) -> Json {
        let phase = self.phase();
        let left = self
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs();
        let mut fields = vec![
            ("attempt_id", Json::string(&self.id)),
            ("account_id", Json::string(&self.account_id)),
            ("provider", Json::string(self.provider.as_str())),
            ("status", Json::string(phase.name())),
            ("redirect_uri", Json::string(&self.redirect_uri)),
            ("expires_at", Json::string(&self.expires_at)),
            (
                "seconds_left",
                Json::from(if phase.open() { left } else { 0 }),
            ),
        ];
        if phase.open() {
            fields.push(("authorize_url", Json::string(&self.authorize_url)));
        }
        match &phase {
            Phase::Connected { account_id } => {
                fields.push(("connected_account_id", Json::string(account_id)));
            }
            Phase::Failed { code, message } => fields.push((
                "error",
                Json::object(vec![
                    ("code", Json::string(code)),
                    ("message", Json::string(message)),
                ]),
            )),
            _ => {}
        }
        Json::object(fields)
    }
}

#[derive(Default)]
pub struct OAuthAttempts {
    attempts: Mutex<Vec<Arc<Attempt>>>,
}

impl OAuthAttempts {
    pub fn new() -> Self {
        Self::default()
    }

    fn open_for(&self, account_id: &str) -> bool {
        self.attempts.lock().is_ok_and(|list| {
            list.iter()
                .any(|item| item.account_id == account_id && item.phase().open())
        })
    }

    fn insert(&self, attempt: Arc<Attempt>) {
        if let Ok(mut list) = self.attempts.lock() {
            list.push(attempt);
            let finished = list.iter().filter(|item| !item.phase().open()).count();
            let mut drop_count = finished.saturating_sub(KEEP_FINISHED);
            list.retain(|item| {
                if drop_count > 0 && !item.phase().open() {
                    drop_count -= 1;
                    return false;
                }
                true
            });
        }
    }

    fn find(&self, id: &str) -> Option<Arc<Attempt>> {
        self.attempts
            .lock()
            .ok()
            .and_then(|list| list.iter().find(|item| item.id == id).cloned())
    }
}

pub(super) fn random_text(bytes: usize) -> MailResult<String> {
    crate::subscription::encoding::random_bytes(bytes)
        .map(|raw| crate::subscription::encoding::base64url(&raw))
        .map_err(|message| MailError::new(503, "randomness_unavailable", message))
}

pub fn start(service: &Arc<MailService>, account_id: &str, body: &Json) -> MailResult<Json> {
    let account = accounts::find(service, account_id)?;
    let provider = profile::resolve_account_provider(&account).ok_or_else(|| {
        MailError::new(500, "account_provider_missing", "account has no provider")
    })?;
    let oauth = profile::oauth_profile(provider).ok_or_else(|| {
        MailError::new(
            400,
            "invalid_provider",
            "IMAP/SMTP accounts do not use browser OAuth",
        )
    })?;
    let include_write = flow::start_options(body)?;
    if service.oauth.open_for(account_id) {
        return Err(MailError::conflict(
            "oauth_in_progress",
            "a sign-in for this account is already waiting; cancel it first",
        ));
    }
    let app = resolve_app(service, provider)?;
    let hint = account
        .get("email")
        .and_then(Json::as_str)
        .map(str::to_string);
    let (attempt, context) = build_flow(
        service,
        account_id,
        provider,
        oauth,
        app,
        include_write,
        hint.as_deref(),
    )?;
    service.oauth.insert(Arc::clone(&attempt));
    flow::emit_oauth(service, &attempt, "pending");
    if let Err(error) = std::thread::Builder::new()
        .name("mail-oauth".to_string())
        .spawn(move || context.run())
    {
        attempt.set(Phase::Failed {
            code: "oauth_thread_failed".to_string(),
            message: error.to_string(),
        });
        return Err(MailError::new(
            500,
            "oauth_thread_failed",
            error.to_string(),
        ));
    }
    Ok(attempt.view())
}

fn resolve_app(service: &MailService, provider: ProviderKind) -> MailResult<apps::AppCredentials> {
    apps::resolve_app(&*service.credentials, provider)?.ok_or_else(|| {
        MailError::conflict(
            "oauth_app_missing",
            format!(
                "no OAuth client is configured for {}; save one with PUT /v1/mail/providers/{}/app or set the HUTCH_MAIL_* client environment variables",
                provider.label(),
                provider.as_str()
            ),
        )
    })
}

fn build_flow(
    service: &Arc<MailService>,
    account_id: &str,
    provider: ProviderKind,
    oauth: &'static profile::OAuthProfile,
    app: apps::AppCredentials,
    include_write: bool,
    hint: Option<&str>,
) -> MailResult<(Arc<Attempt>, flow::Flow)> {
    let tcp = crate::oauth::listener::bind(None)
        .map_err(|message| MailError::conflict("oauth_port_unavailable", message))?;
    let port = tcp
        .local_addr()
        .map_err(|error| MailError::new(500, "oauth_listener_failed", error.to_string()))?
        .port();
    let redirect_uri = format!(
        "http://127.0.0.1:{port}{}",
        crate::oauth::listener::CALLBACK_PATH
    );
    let state = random_text(24)?;
    let verifier = random_text(32)?;
    let challenge = super::encoding::pkce_challenge(&verifier);
    let scopes = profile::requested_scopes(provider, include_write);
    let url = flow::authorize_url(
        oauth,
        &app,
        &scopes,
        &redirect_uri,
        &state,
        &challenge,
        hint,
    );
    let expires_at = crate::time::add_seconds(&crate::time::now_rfc3339(), TIMEOUT.as_secs())
        .unwrap_or_else(crate::time::now_rfc3339);
    let attempt = Arc::new(Attempt {
        id: random_text(12)?,
        account_id: account_id.to_string(),
        provider,
        redirect_uri: redirect_uri.clone(),
        authorize_url: url,
        deadline: Instant::now() + TIMEOUT,
        expires_at,
        phase: Mutex::new(Phase::Pending),
        cancel: AtomicBool::new(false),
    });
    let context = flow::Flow {
        service: Arc::clone(service),
        attempt: Arc::clone(&attempt),
        listener: tcp,
        state,
        verifier,
        redirect_uri,
        scopes,
        account_id: account_id.to_string(),
        provider,
        app,
    };
    Ok((attempt, context))
}

pub fn status(service: &MailService, attempt_id: &str) -> MailResult<Json> {
    service
        .oauth
        .find(attempt_id)
        .map(|attempt| attempt.view())
        .ok_or_else(|| {
            MailError::not_found("oauth_attempt_not_found", "no such mail sign-in attempt")
        })
}

pub fn cancel(service: &MailService, attempt_id: &str) -> MailResult<Json> {
    let attempt = service.oauth.find(attempt_id).ok_or_else(|| {
        MailError::not_found("oauth_attempt_not_found", "no such mail sign-in attempt")
    })?;
    match attempt.phase() {
        Phase::Exchanging => {
            return Err(MailError::conflict(
                "oauth_exchanging",
                "the sign-in is already finishing and can no longer be cancelled",
            ));
        }
        Phase::Pending => {
            attempt.cancel.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + Duration::from_secs(2);
            while attempt.phase() == Phase::Pending && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        _ => {}
    }
    let view = attempt.view();
    flow::emit_oauth(
        service,
        &attempt,
        view.get("status").and_then(Json::as_str).unwrap_or(""),
    );
    Ok(view)
}

#[cfg(test)]
mod tests;
