//! The ZeroClaw daemon supervisor: install, start, stop, health-check, update
//! and log capture. Readiness is always the ACP initialize handshake.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

mod acp;
mod agents;
mod approvals;
pub mod coding;
mod health;
mod install;
mod lifecycle;
mod logs;
mod persistent;
mod pin;
mod pin_cache;
pub mod release;
mod runtime;
mod sessions;
mod settings;
mod state;
mod turn;
mod verify;

pub mod paths;

pub use coding::{CodingError, CodingLane, CodingSettings, CodingStart};
pub use install::{InstalledRecord, UpdateReceipt, install_binary, installed_record};
pub use pin::Pin;
pub use sessions::{ConversationSession, DEFAULT_POOL_CAP, IDLE_CLOSE, SessionOpening};
pub use settings::{SupervisorConfig, SupervisorError};

pub type InboundObserver = Arc<dyn Fn(&str) + Send + Sync>;
pub use state::{DaemonState, Failure, FailureKind, IntendedState, RunRecord, RunState, Status};

use crate::policy::PolicyGate;
use crate::provider::proxy::{self, ProxyAttribution, ProxyServer};

use logs::LogFile;
use state::Tracker;

#[derive(Clone, Debug)]
pub struct PromptTurn {
    pub prompt: String,
    pub bot_id: String,
    pub private: Option<crate::private::PrivateStart>,
    pub turn: u32,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub origin_channel: Option<String>,
    pub origin_ref: Option<String>,
    pub persistent: Option<crate::persistent::PersistentRun>,
    /// The conversation this turn answers, so its session is kept and reused.
    pub conversation: Option<ConversationSession>,
}

impl PromptTurn {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            bot_id: "default".to_string(),
            private: None,
            turn: 1,
            provider: "unconfigured".to_string(),
            model: "unconfigured".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            origin_channel: None,
            origin_ref: None,
            persistent: None,
            conversation: None,
        }
    }

    pub fn probe() -> Self {
        Self::new("probe: no prompt sent (S1.3 readiness check)")
    }
}

#[derive(Clone, Debug)]
pub struct StartReceipt {
    pub pid: u32,
    pub start_to_ready_ms: u64,
    pub restarted: bool,
}

#[derive(Clone, Debug)]
pub struct StopReceipt {
    pub was_running: bool,
}

pub struct Supervisor {
    shared: Arc<runtime::Shared>,
    coding: Arc<CodingLane>,
    private: Arc<crate::private::PrivateRuns>,
}

impl Supervisor {
    pub fn new(config: SupervisorConfig) -> Result<Self, SupervisorError> {
        config.validate()?;
        paths::ensure_dirs(&config.app_data).map_err(|error| SupervisorError::Io {
            context: "create app-data directories".to_string(),
            source: error,
        })?;
        let log = LogFile::open(&paths::log_path(&config.app_data)).map_err(|error| {
            SupervisorError::Io {
                context: "open supervisor log".to_string(),
                source: error,
            }
        })?;
        let installed = install::read_installed(&config.app_data)?;
        let (store, private, policy, push) = open_store_and_policy(&config)?;
        let (proxy, attribution, proxy_base) = match start_proxy(&config, &store, &policy) {
            Ok(value) => value,
            Err(error) => return Err(record_proxy_failure(&config, installed, &log, error)),
        };
        let coding_settings = CodingSettings {
            binary: config.coding_binary.clone(),
            start_timeout: config.coding_start_timeout,
            turn_timeout: config.coding_turn_timeout,
            teardown_timeout: config.coding_teardown_timeout,
        };
        let coding = Arc::new(CodingLane::new(
            Arc::clone(&store),
            Arc::clone(&policy),
            Arc::clone(&attribution),
            proxy_base.clone(),
            config.app_data.clone(),
            coding_settings,
        ));
        let tracker = Tracker::new(config.max_restarts, installed);
        let runs = Arc::clone(&attribution);
        policy.set_agent_runs(Some(Arc::new(move |agent: &str| runs.busy(agent))));
        let shared = Arc::new(runtime::Shared::new(
            config,
            tracker,
            log,
            store,
            policy,
            push,
            Arc::clone(&private),
            proxy_base,
            attribution,
            proxy,
        ));
        {
            let mut state = runtime::lock(&shared.inner);
            runtime::persist_locked(&shared, &mut state);
        }
        health::spawn_health_thread(Arc::clone(&shared));
        Ok(Self {
            shared,
            coding,
            private,
        })
    }

    pub fn private_runs(&self) -> Arc<crate::private::PrivateRuns> {
        Arc::clone(&self.private)
    }

    pub fn bridge_registry(&self) -> Arc<crate::agent_bridge::Registry> {
        Arc::clone(&self.shared.bridge)
    }

    pub fn persistent_registry(&self) -> Arc<crate::persistent::PersistentRegistry> {
        Arc::clone(&self.shared.persistent)
    }

    pub fn install(
        &mut self,
        source: &Path,
        pin: &Pin,
    ) -> Result<InstalledRecord, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        let record = install::install_binary(&self.shared.config.app_data, source, pin)?;
        {
            let mut state = runtime::lock(&self.shared.inner);
            state.installed = Some(record.clone());
            runtime::persist_locked(&self.shared, &mut state);
        }
        self.shared.changed.notify_all();
        self.shared.log.note(&format!(
            "installed ZeroClaw {} ({}) sha256={}",
            pin.version,
            pin.short_commit(),
            pin.sha256
        ));
        Ok(record)
    }

    pub fn start(&mut self) -> Result<StartReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        let busy = {
            let state = runtime::lock(&self.shared.inner);
            let has_child = runtime::lock(&self.shared.current).is_some();
            has_child
                || matches!(
                    state.daemon,
                    DaemonState::Ready
                        | DaemonState::Starting
                        | DaemonState::Restarting
                        | DaemonState::Stopping
                )
        };
        if busy {
            return Err(SupervisorError::AlreadyRunning);
        }
        {
            let mut state = runtime::lock(&self.shared.inner);
            state.request_start();
            runtime::persist_locked(&self.shared, &mut state);
        }
        self.shared.log.note("start requested");
        self.shared.changed.notify_all();
        runtime::spawn_child_locked(&self.shared, false)
    }

    pub fn stop(&mut self) -> Result<StopReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::stop_locked(&self.shared)
    }

    pub fn health_check(&mut self) -> Result<Duration, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::health_check_locked(&self.shared)
    }

    pub fn begin_run(&mut self, turn: PromptTurn) -> Result<RunRecord, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::begin_run_locked(&self.shared, turn)
    }

    pub fn update(&mut self, source: &Path, pin: &Pin) -> Result<UpdateReceipt, SupervisorError> {
        let _guard = runtime::lock(&self.shared.operation);
        lifecycle::update_locked(&self.shared, source, pin)
    }

    /// The engine binary, its pin and ZeroClaw's config directory.
    pub fn engine(&self) -> Result<(PathBuf, Pin, PathBuf), SupervisorError> {
        runtime::engine(&self.shared)
    }

    pub fn status(&self) -> Status {
        let state = runtime::lock(&self.shared.inner);
        state.status(self.shared.log.path().to_path_buf())
    }

    pub fn log_path(&self) -> PathBuf {
        self.shared.log.path().to_path_buf()
    }

    pub fn log_tail(&self, lines: usize) -> Vec<String> {
        self.shared.log.tail(lines)
    }

    /// Swap the running policy gate's policy snapshot. In-flight decisions
    /// keep their snapshot; the next decision sees the new policy.
    pub fn reload_policy(&self) -> Arc<crate::policy::config::PolicyFiles> {
        self.shared.policy.reload()
    }

    pub fn shutdown(&mut self) -> Result<(), SupervisorError> {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        self.coding.shutdown();
        let outcome = self.stop();
        self.shared.proxy.shutdown();
        outcome.map(|_| ())
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        self.coding.shutdown();
        let _ = self.stop();
        self.shared.proxy.shutdown();
    }
}

impl Supervisor {
    pub fn coding_start(&self, request: CodingStart) -> Result<crate::json::Json, CodingError> {
        self.coding.start(request)
    }

    pub fn coding_diff(&self, run_id: &str) -> Result<Option<crate::json::Json>, CodingError> {
        self.coding.diff(run_id)
    }

    pub fn coding_apply(&self, run_id: &str) -> Result<crate::json::Json, CodingError> {
        self.coding.apply(run_id)
    }

    pub fn coding_discard(&self, run_id: &str) -> Result<crate::json::Json, CodingError> {
        self.coding.discard(run_id)
    }

    pub(crate) fn coding_cancel(&self, run_id: &str) -> Result<bool, CodingError> {
        self.coding.cancel(run_id)
    }
}

type Core = (
    Arc<crate::store::Store>,
    Arc<crate::private::PrivateRuns>,
    Arc<PolicyGate>,
    Arc<crate::push::PushService>,
);

fn open_store_and_policy(config: &SupervisorConfig) -> Result<Core, SupervisorError> {
    let store = Arc::new(
        crate::store::Store::open(paths::transcript_path(&config.app_data))
            .map_err(|error| SupervisorError::Store(error.to_string()))?,
    );
    store
        .recover_interrupted_runs(&crate::time::now_rfc3339())
        .map_err(|error| SupervisorError::Store(error.to_string()))?;
    let private = Arc::new(crate::private::PrivateRuns::new());
    let credentials = config.credential_store.clone().unwrap_or_else(|| {
        Arc::new(crate::provider::SystemCredentials::for_app_data(
            &config.app_data,
        ))
    });
    let transport = config
        .http_transport
        .clone()
        .unwrap_or_else(|| Arc::new(crate::provider::SystemHttp));
    let policy = Arc::new(
        PolicyGate::open_with_checker(
            &config.app_data,
            Arc::clone(&store),
            Arc::clone(&private),
            Arc::clone(&transport),
            Arc::clone(&credentials),
        )
        .map_err(SupervisorError::Policy)?,
    );
    let push = Arc::new(crate::push::PushService::new(
        &config.app_data,
        Arc::clone(&store),
        transport,
        credentials,
        config
            .push_credential_reference
            .clone()
            .unwrap_or_else(crate::push::default_credential_reference),
    ));
    let hook_push = Arc::clone(&push);
    policy.set_park_hook(Some(Arc::new(move |approval| {
        hook_push.notify_parked(approval)
    })));
    Ok((store, private, policy, push))
}

fn start_proxy(
    config: &SupervisorConfig,
    store: &Arc<crate::store::Store>,
    policy: &Arc<PolicyGate>,
) -> Result<(ProxyServer, Arc<ProxyAttribution>, String), String> {
    let attribution = Arc::new(ProxyAttribution::new());
    let credentials = config
        .credential_store
        .clone()
        .unwrap_or_else(proxy::system_credentials);
    let proxy = ProxyServer::start_with_policy(
        config.app_data.clone(),
        Arc::clone(store),
        proxy::system_http(),
        credentials,
        Arc::clone(&attribution),
        config.proxy_port,
        policy.snapshot(),
    )?;
    let proxy_base = proxy.base_url().to_string();
    Ok((proxy, attribution, proxy_base))
}

fn record_proxy_failure(
    config: &SupervisorConfig,
    installed: Option<InstalledRecord>,
    log: &LogFile,
    error: String,
) -> SupervisorError {
    let message = format!("provider proxy unavailable: {error}");
    let mut state = Tracker::new(config.max_restarts, installed);
    state.fail(FailureKind::SpawnFailed, message.clone(), Vec::new());
    let text = state.status(log.path().to_path_buf()).to_json().to_string();
    let _ = paths::write_atomic(&paths::state_path(&config.app_data), &text);
    log.note(&message);
    SupervisorError::Proxy { message }
}
