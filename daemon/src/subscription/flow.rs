//! The one ChatGPT sign-in attempt the daemon may have open at a time. It
//! owns the callback listener thread and reports the attempt's phase; a new
//! start replaces an open attempt, and cancel stops the listener.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::json::Json;
use crate::setup::SetupError;

use super::callback::{self, Attempt, Phase};
use super::config::Deps;
use super::signin;

struct Live {
    authorize_url: String,
    redirect_uri: String,
    started_at: u64,
    expires_at: u64,
    phase: Arc<Mutex<Phase>>,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptView {
    pub phase: Phase,
    pub authorize_url: String,
    pub redirect_uri: String,
    pub started_at: u64,
    pub expires_at: u64,
}

impl AttemptView {
    pub fn to_json(&self) -> Json {
        let open = self.phase == Phase::Pending;
        let mut entries = vec![
            ("status", Json::string(self.phase.as_str())),
            ("started_at", Json::from(self.started_at)),
            ("expires_at", Json::from(self.expires_at)),
            ("redirect_uri", Json::string(&self.redirect_uri)),
            (
                "authorize_url",
                if open {
                    Json::string(&self.authorize_url)
                } else {
                    Json::Null
                },
            ),
        ];
        match &self.phase {
            Phase::Failed { code, message } => {
                entries.push(("error_code", Json::string(code)));
                entries.push(("error", Json::string(message)));
            }
            Phase::Connected { email, plan_usage } => {
                entries.push(("email", Json::from(email.clone())));
                entries.push(("plan_usage", Json::Bool(*plan_usage)));
            }
            _ => {}
        }
        Json::object(entries)
    }
}

#[derive(Default)]
pub struct SignInFlow {
    live: Mutex<Option<Live>>,
}

impl SignInFlow {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a new attempt and returns where to send the browser.
    pub fn start(
        &self,
        app_data: &Path,
        deps: &Deps,
        new_account: bool,
    ) -> Result<AttemptView, SetupError> {
        let mut live = self
            .live
            .lock()
            .map_err(|_| SetupError::unavailable("sign_in_unavailable", "sign-in lock poisoned"))?;
        if let Some(previous) = live.take() {
            previous.cancel.store(true, Ordering::SeqCst);
        }
        let (pending, listener) = signin::begin(app_data, deps, new_account)?;
        let phase = Arc::new(Mutex::new(Phase::Pending));
        let cancel = Arc::new(AtomicBool::new(false));
        let next = Live {
            authorize_url: pending.authorize_url.clone(),
            redirect_uri: pending.redirect_uri.clone(),
            started_at: pending.started_at,
            expires_at: pending.expires_at,
            phase: Arc::clone(&phase),
            cancel: Arc::clone(&cancel),
        };
        let attempt = Attempt {
            app_data: app_data.to_path_buf(),
            deps: deps.clone(),
            pending,
            phase,
            cancel,
        };
        std::thread::Builder::new()
            .name("hutch-chatgpt-sign-in".to_string())
            .spawn(move || callback::serve(listener, attempt))
            .map_err(|error| SetupError::unavailable("callback_unavailable", error.to_string()))?;
        let view = view_of(&next);
        *live = Some(next);
        Ok(view)
    }

    /// Stops an open attempt. Returns whether one was open.
    pub fn cancel(&self) -> bool {
        let Ok(live) = self.live.lock() else {
            return false;
        };
        let Some(current) = live.as_ref() else {
            return false;
        };
        let open = current
            .phase
            .lock()
            .is_ok_and(|phase| *phase == Phase::Pending);
        if open {
            current.cancel.store(true, Ordering::SeqCst);
            if let Ok(mut phase) = current.phase.lock() {
                *phase = Phase::Cancelled;
            }
        }
        open
    }

    pub fn view(&self) -> Option<AttemptView> {
        let live = self.live.lock().ok()?;
        live.as_ref().map(view_of)
    }
}

fn view_of(live: &Live) -> AttemptView {
    let phase = live
        .phase
        .lock()
        .map(|phase| phase.clone())
        .unwrap_or(Phase::Failed {
            code: "sign_in_unavailable".to_string(),
            message: "sign-in state lock poisoned".to_string(),
        });
    let phase = if phase == Phase::Pending && super::store::now() > live.expires_at {
        Phase::Expired
    } else {
        phase
    };
    AttemptView {
        phase,
        authorize_url: live.authorize_url.clone(),
        redirect_uri: live.redirect_uri.clone(),
        started_at: live.started_at,
        expires_at: live.expires_at,
    }
}
