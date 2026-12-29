//! Platform sign-in through a loopback redirect (RFC 8252). Hutch listens on
//! 127.0.0.1, the user approves in their own browser with their own OAuth app
//! (bring-your-own client id and secret in the OS keychain), and the returned
//! code is exchanged for tokens that go straight to the keychain through the
//! account store. Only one sign-in per platform can wait at a time.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::studio::util::{
    RouteError, bad_request, conflict, error, not_found, optional_string, reject_unknown, valid_id,
};
use crate::studio::{StudioService, accounts};
use crate::subscription::encoding::{base64url, random_bytes};

mod apps;
mod begin;
mod exchange;
use crate::oauth::listener;
mod profile;

pub use apps::{list as list_apps, put as put_app, remove as remove_app};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
const KEEP_FINISHED: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Pending,
    Exchanging,
    Connected { account_id: String, label: String },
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

    fn open(&self) -> bool {
        matches!(self, Self::Pending | Self::Exchanging)
    }
}

struct Attempt {
    id: String,
    platform: &'static str,
    redirect_uri: String,
    deadline: Instant,
    expires_at: String,
    phase: Mutex<Phase>,
    cancel: AtomicBool,
}

impl Attempt {
    fn phase(&self) -> Phase {
        self.phase
            .lock()
            .map(|phase| phase.clone())
            .unwrap_or(Phase::Cancelled)
    }

    fn set(&self, next: Phase) {
        if let Ok(mut phase) = self.phase.lock() {
            *phase = next;
        }
    }

    fn view(&self, authorize_url: Option<&str>) -> Json {
        let phase = self.phase();
        let left = self
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs();
        let mut fields = vec![
            ("attempt_id", Json::string(&self.id)),
            ("platform", Json::string(self.platform)),
            ("status", Json::string(phase.name())),
            ("redirect_uri", Json::string(&self.redirect_uri)),
            ("expires_at", Json::string(&self.expires_at)),
            (
                "seconds_left",
                Json::from(if phase.open() { left } else { 0 }),
            ),
        ];
        if let Some(url) = authorize_url {
            fields.push(("authorize_url", Json::string(url)));
        }
        match &phase {
            Phase::Connected { account_id, label } => {
                fields.push(("account_id", Json::string(account_id)));
                fields.push(("label", Json::string(label)));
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
pub struct OAuthManager {
    attempts: Mutex<Vec<Arc<Attempt>>>,
}

impl OAuthManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn open_for(&self, platform: &str) -> bool {
        self.attempts.lock().is_ok_and(|list| {
            list.iter()
                .any(|item| item.platform == platform && item.phase().open())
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

fn reserved(account_id: &str) -> bool {
    matches!(account_id, "oauth_app" | "staging")
}

fn start_options(body: &Json) -> Result<(Option<String>, Option<String>), RouteError> {
    reject_unknown(body, &["account_id", "label"], "sign-in")?;
    let account_id = optional_string(body, "account_id", "sign-in")?;
    if account_id
        .as_deref()
        .is_some_and(|id| !valid_id(id) || reserved(id))
    {
        return Err(bad_request(
            "invalid_field",
            "account_id is malformed or reserved",
        ));
    }
    let label =
        optional_string(body, "label", "sign-in")?.map(|text| text.chars().take(80).collect());
    Ok((account_id, label))
}

fn random_text(bytes: usize) -> Result<String, RouteError> {
    random_bytes(bytes)
        .map(|raw| base64url(&raw))
        .map_err(|message| error(503, "randomness_unavailable", message))
}

/// Open a loopback listener and return the URL the user must visit.
pub fn start(
    service: &Arc<StudioService>,
    platform: &str,
    body: &Json,
) -> Result<Json, RouteError> {
    start_with(service, platform, body, DEFAULT_TIMEOUT)
}

pub fn start_with(
    service: &Arc<StudioService>,
    platform: &str,
    body: &Json,
    timeout: Duration,
) -> Result<Json, RouteError> {
    let profile = profile::profile(platform).ok_or_else(|| {
        bad_request(
            "invalid_platform",
            "sign-in supports youtube, instagram and tiktok",
        )
    })?;
    let (account_id, label) = start_options(body)?;
    let app = begin::load_app(service, profile)?;
    let (listener, port) = begin::bind_listener(app.redirect_port)?;
    let redirect_uri = format!("http://127.0.0.1:{port}{}", listener::CALLBACK_PATH);
    let state = random_text(24)?;
    let (verifier, challenge) = begin::pkce_pair(profile)?;
    let url = profile::authorize_url(
        profile,
        &app.client_id,
        &redirect_uri,
        &state,
        challenge.as_deref(),
    );
    let attempt = begin::new_attempt(profile, &redirect_uri, timeout)?;
    let job = exchange::Job {
        profile,
        app,
        redirect_uri,
        verifier,
        account_id,
        label,
    };
    service.oauth.insert(Arc::clone(&attempt));
    spawn(
        Arc::clone(service),
        Arc::clone(&attempt),
        listener,
        job,
        state,
    )?;
    Ok(attempt.view(Some(&url)))
}

fn spawn(
    service: Arc<StudioService>,
    attempt: Arc<Attempt>,
    listener: TcpListener,
    job: exchange::Job,
    state: String,
) -> Result<(), RouteError> {
    let failed = Arc::clone(&attempt);
    std::thread::Builder::new()
        .name("studio-oauth".to_string())
        .spawn(move || run(&service, &attempt, listener, &job, &state))
        .map(|_| ())
        .map_err(|err| {
            failed.set(Phase::Cancelled);
            error(500, "oauth_thread_failed", err.to_string())
        })
}

fn run(
    service: &Arc<StudioService>,
    attempt: &Attempt,
    listener: TcpListener,
    job: &exchange::Job,
    state: &str,
) {
    let outcome = listener::wait_for_code(&listener, state, attempt.deadline, &attempt.cancel);
    drop(listener);
    let code = match outcome {
        Ok(code) => code,
        Err(stop) => {
            attempt.set(match stop {
                listener::Stop::Cancelled => Phase::Cancelled,
                listener::Stop::Expired => Phase::Expired,
                listener::Stop::Denied(reason) => Phase::Failed {
                    code: "oauth_denied".to_string(),
                    message: format!("{} did not grant access: {reason}", job.profile.label),
                },
                listener::Stop::Unavailable(message) => Phase::Failed {
                    code: "oauth_listener_failed".to_string(),
                    message,
                },
            });
            return;
        }
    };
    attempt.set(Phase::Exchanging);
    let finished = exchange::complete(service, job, &code).and_then(|body| save(service, &body));
    attempt.set(match finished {
        Ok((account_id, label)) => Phase::Connected { account_id, label },
        Err(failure) => Phase::Failed {
            code: failure.code,
            message: service.scrub_text(&failure.message),
        },
    });
}

fn save(service: &StudioService, body: &Json) -> Result<(String, String), exchange::Failure> {
    let _guard = service.lock_ops();
    let view = accounts::upsert_account(service, body)
        .map_err(|(_, code, message)| exchange::Failure { code, message })?;
    drop(_guard);
    service.notify_changed();
    let text = |key: &str| {
        view.get(key)
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string()
    };
    Ok((text("account_id"), text("label")))
}

pub fn status(service: &StudioService, attempt_id: &str) -> Result<Json, RouteError> {
    service
        .oauth
        .find(attempt_id)
        .map(|attempt| attempt.view(None))
        .ok_or_else(|| not_found("oauth_attempt_not_found", "no such sign-in attempt"))
}

/// Stop a waiting sign-in. A finished attempt is returned unchanged.
pub fn cancel(service: &StudioService, attempt_id: &str) -> Result<Json, RouteError> {
    let attempt = service
        .oauth
        .find(attempt_id)
        .ok_or_else(|| not_found("oauth_attempt_not_found", "no such sign-in attempt"))?;
    match attempt.phase() {
        Phase::Exchanging => {
            return Err(conflict(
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
    Ok(attempt.view(None))
}
