//! Start-up steps of a sign-in: the saved app, the loopback listener, PKCE and the
//! attempt record. Split out of `oauth.rs` to keep each unit small.

use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Attempt, Phase, apps, listener, profile, random_text};
use crate::studio::StudioService;
use crate::studio::util::{RouteError, conflict, error};

/// The user's saved OAuth app, refusing when none is saved or a sign-in already waits.
pub(super) fn load_app(
    service: &Arc<StudioService>,
    profile: &'static profile::Profile,
) -> Result<apps::App, RouteError> {
    let app = apps::load(service, profile.platform)?.ok_or_else(|| {
        conflict(
            "oauth_app_missing",
            format!(
                "save your {} OAuth client id and secret first",
                profile.label
            ),
        )
    })?;
    if service.oauth.open_for(profile.platform) {
        return Err(conflict(
            "oauth_in_progress",
            "a sign-in for this platform is already waiting; cancel it first",
        ));
    }
    Ok(app)
}

pub(super) fn bind_listener(preferred_port: Option<u16>) -> Result<(TcpListener, u16), RouteError> {
    let listener = listener::bind(preferred_port)
        .map_err(|message| conflict("oauth_port_unavailable", message))?;
    let port = listener
        .local_addr()
        .map_err(|err| error(500, "oauth_listener_failed", err.to_string()))?
        .port();
    Ok((listener, port))
}

/// PKCE verifier and challenge, or neither for providers that do not use PKCE.
pub(super) fn pkce_pair(
    profile: &'static profile::Profile,
) -> Result<(Option<String>, Option<String>), RouteError> {
    let verifier = match profile.pkce {
        profile::Pkce::Off => None,
        _ => Some(random_text(32)?),
    };
    let challenge = verifier
        .as_deref()
        .and_then(|value| profile::challenge(profile.pkce, value));
    Ok((verifier, challenge))
}

pub(super) fn new_attempt(
    profile: &'static profile::Profile,
    redirect_uri: &str,
    timeout: Duration,
) -> Result<Arc<Attempt>, RouteError> {
    Ok(Arc::new(Attempt {
        id: random_text(12)?,
        platform: profile.platform,
        redirect_uri: redirect_uri.to_string(),
        deadline: Instant::now() + timeout,
        expires_at: crate::studio::util::add_seconds(
            &crate::time::now_rfc3339(),
            timeout.as_secs(),
        )
        .unwrap_or_default(),
        phase: Mutex::new(Phase::Pending),
        cancel: AtomicBool::new(false),
    }))
}
