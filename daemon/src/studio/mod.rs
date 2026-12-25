//! Creator Studio Phase 2: local-first content plans and campaigns, derived
//! multi-platform variants with local constraint checks, a native social
//! publishing seam with a strict approval gate, idempotent dispatch with
//! exponential backoff, routines scheduling and creator workflow presets.

pub mod accounts;
mod fit;
pub mod model;
pub mod oauth;
mod plans;
pub mod platform;
pub mod preflight;
pub mod provenance;
mod publish;
pub mod publisher;
mod schedule_time;
mod scheduler;
pub mod settings;
pub mod staging;
mod store;
#[cfg(test)]
mod tests;
mod tools;
mod util;
pub mod videogen;
mod workflows;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::json::Json;
use crate::policy::snapshot::PolicySnapshot;
use crate::provider::credentials::CredentialStore;
use crate::provider::{HttpTransport, SystemHttp};
use crate::scrub::SecretScrubber;
use crate::store::Store;

pub use util::RouteError;

pub struct StudioService {
    pub(crate) app_data: PathBuf,
    pub(crate) workspace: PathBuf,
    pub(crate) store: Arc<Store>,
    pub(crate) policy: Arc<PolicySnapshot>,
    pub(crate) credentials: Arc<dyn CredentialStore>,
    pub(crate) scrubber: SecretScrubber,
    pub(crate) transport: Arc<dyn HttpTransport>,
    pub(crate) videogen: videogen::VideoGenManager,
    pub(crate) oauth: oauth::OAuthManager,
    pub(crate) op_lock: Mutex<()>,
    refresh_lock: Mutex<()>,
    wake: Mutex<()>,
    changed: Condvar,
}

impl StudioService {
    /// Cheap constructor: no filesystem scan and no thread. The service shares
    /// the daemon scheduler tick and sleeps on `changed` until the next slot.
    pub fn new(
        app_data: PathBuf,
        workspace: PathBuf,
        store: Arc<Store>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Self {
        Self::with_transport(
            app_data,
            workspace,
            store,
            credentials,
            Arc::new(SystemHttp),
        )
    }

    pub fn with_transport(
        app_data: PathBuf,
        workspace: PathBuf,
        store: Arc<Store>,
        credentials: Arc<dyn CredentialStore>,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        let policy = PolicySnapshot::load(&app_data);
        Self::with_policy_and_transport(app_data, workspace, store, policy, credentials, transport)
    }

    pub(crate) fn with_policy_and_transport(
        app_data: PathBuf,
        workspace: PathBuf,
        store: Arc<Store>,
        policy: Arc<PolicySnapshot>,
        credentials: Arc<dyn CredentialStore>,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        let scrubber = SecretScrubber::new(app_data.clone(), Arc::clone(&credentials));
        Self {
            app_data,
            workspace,
            store,
            policy,
            credentials,
            scrubber,
            transport,
            videogen: videogen::VideoGenManager::new(),
            oauth: oauth::OAuthManager::new(),
            op_lock: Mutex::new(()),
            refresh_lock: Mutex::new(()),
            wake: Mutex::new(()),
            changed: Condvar::new(),
        }
    }

    pub fn set_videogen_clock_and_policy(
        &mut self,
        clock: Arc<dyn videogen::PollClock>,
        poll_policy: videogen::PollPolicy,
    ) {
        self.videogen = videogen::VideoGenManager::with_clock_and_policy(clock, poll_policy);
    }

    pub(crate) fn lock_ops(&self) -> MutexGuard<'_, ()> {
        lock(&self.op_lock)
    }

    /// Serialize OAuth refreshes so concurrent callers never rotate the same
    /// refresh token twice; later waiters reload the token persisted by the first.
    pub(crate) fn lock_refresh(&self) -> MutexGuard<'_, ()> {
        lock(&self.refresh_lock)
    }

    pub fn notify_changed(&self) {
        let _guard = lock(&self.wake);
        self.changed.notify_all();
    }

    /// Sleep on the condvar until a plan mutation or the timeout, whichever
    /// comes first. Returns true when notified (never busy-waits).
    pub fn wait_for_change(&self, timeout: Duration) -> bool {
        let guard = lock(&self.wake);
        let (_guard, result) = self
            .changed
            .wait_timeout(guard, timeout)
            .unwrap_or_else(|error| error.into_inner());
        !result.timed_out()
    }

    pub fn scrub_text(&self, text: &str) -> String {
        self.scrubber.scrub_text(text)
    }

    pub(crate) fn log(&self, message: &str) {
        let path = self.app_data.join("logs").join("studio.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(metadata) = std::fs::metadata(&path)
            && metadata.len() > 1_048_576
        {
            let _ = std::fs::remove_file(&path);
        }
        let scrubbed = self.scrub_text(message).replace(['\r', '\n'], " ");
        let line = format!("{} {}\n", crate::time::now_rfc3339(), scrubbed);
        use std::io::Write as _;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// Earliest slot that needs the scheduler: a scheduled post, a retry, or a
    /// stale publishing attempt that needs reconciliation.
    pub(crate) fn next_due_epoch(&self) -> Result<Option<i64>, String> {
        let summaries =
            store::list_plan_summaries(&self.app_data).map_err(|(_, _, message)| message)?;
        let mut earliest: Option<i64> = None;
        for summary in summaries {
            let Some(plan_id) = summary.get("plan_id").and_then(Json::as_str) else {
                continue;
            };
            let doc =
                store::load_plan(&self.app_data, plan_id).map_err(|(_, _, message)| message)?;
            for item in doc
                .get("items")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
            {
                for key in ["scheduled_for", "next_attempt_at"] {
                    let stamp = if key == "scheduled_for" {
                        item.get("scheduled_for")
                            .and_then(Json::as_str)
                            .and_then(|v| util::parse_utc(v).ok())
                    } else {
                        item.get("provider")
                            .and_then(|p| p.get("next_attempt_at"))
                            .and_then(Json::as_str)
                            .and_then(|v| util::parse_utc(v).ok())
                    };
                    if let Some(epoch) = stamp {
                        let state = model::item_state(item);
                        let due = match key {
                            "scheduled_for" => state == "scheduled",
                            _ => state == "failed" || state == "publishing",
                        };
                        if due {
                            earliest = Some(earliest.map_or(epoch, |current| current.min(epoch)));
                        }
                    }
                }
            }
        }
        Ok(earliest)
    }

    pub fn time_until_next_due(&self, now_epoch: i64) -> Option<Duration> {
        let next = self.next_due_epoch().ok()??;
        let delta = next.saturating_sub(now_epoch).max(0) as u64;
        Some(Duration::from_secs(delta))
    }

    pub fn status(&self) -> Json {
        let plans = store::list_plan_summaries(&self.app_data)
            .map(|items| items.len())
            .unwrap_or(0);
        let accounts = store::load_accounts(&self.app_data)
            .map(|items| items.len())
            .unwrap_or(0);
        let next_due = self.next_due_epoch().ok().flatten().map(util::format_utc);
        Json::object(vec![
            ("available", Json::from(true)),
            ("plans", Json::from(plans)),
            ("accounts", Json::from(accounts)),
            ("next_due_at", Json::from(next_due)),
            (
                "tools",
                Json::from(tools::list().as_array().map(<[Json]>::len).unwrap_or(0)),
            ),
            (
                "adapters",
                Json::Array(
                    ["dry_run", "export_bundle", "youtube", "instagram", "tiktok"]
                        .into_iter()
                        .map(Json::string)
                        .collect(),
                ),
            ),
            (
                "missed_policy_default",
                Json::string("prompt (overdue slots wait for confirmation)"),
            ),
        ])
    }

    pub fn platform_list(&self) -> Json {
        platform::platforms_json()
    }

    pub fn list_tools(&self) -> Json {
        tools::list()
    }

    pub fn call_tool(&self, name: &str, args: &Json) -> Result<Json, RouteError> {
        let _guard = self.lock_ops();
        let result = tools::call(self, name, args);
        drop(_guard);
        if result.is_ok() {
            self.notify_changed();
        }
        result
    }
}

/// The agent tool catalog without a service instance, for the agent bridge.
pub fn tool_catalog() -> Json {
    tools::list()
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
