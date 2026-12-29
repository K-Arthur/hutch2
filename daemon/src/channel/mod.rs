//! The loopback client channel: HTTP/JSON for control and queries, SSE for
//! live run records. The transcript store is the source of truth; the live
//! stream only carries records already appended to it.
mod agent_bridge;
mod automation;
mod bots;
mod caps;
mod coding;
mod create;
mod export;
mod feed;
mod housekeeping;
mod http;
mod hub;
mod ingest;
mod leases;
mod mcp;
mod media;
mod media_assistant;
mod media_stream;
mod private_route;
mod problem;
mod proposals;
mod provider;
mod ready_made;
mod routes;
mod run;
mod server;
mod services;
mod setup;
mod setup_keys;
mod skills;
mod skills_actions;
mod spend;
mod sse;
mod status;
mod studio;
mod studio_videogen;
mod subscription;
pub(crate) mod token;
mod voice;
mod watch;
use crate::supervisor::Supervisor;
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

pub(crate) use run::{PrivateRequest, RunRecordSpec, StartRequest, start_run};

pub fn resolve_token(explicit: Option<&str>, app_data: &Path) -> io::Result<String> {
    token::resolve(explicit, app_data)
}

/// Whether the token for this launch is the shared one in the token file.
pub fn token_is_shared(explicit: Option<&str>) -> bool {
    token::is_shared(explicit)
}

pub struct ChannelConfig {
    pub port: u16,
    pub token: String,
    pub provider: String,
    pub model: String,
}

pub struct Channel {
    state: Arc<ChannelState>,
    addr: SocketAddr,
    server: Option<JoinHandle<()>>,
    hub: Option<JoinHandle<()>>,
    scheduler: Option<JoinHandle<()>>,
    workers: Vec<JoinHandle<()>>,
}

pub(crate) struct ChannelState {
    pub supervisor: Arc<Mutex<Supervisor>>,
    pub store: Arc<crate::store::Store>,
    pub policy: Arc<crate::policy::snapshot::PolicySnapshot>,
    pub config_cache: crate::provider::config_cache::ConfigCache,
    pub ingest: Arc<ingest::Ingest>,
    pub hub: Arc<hub::Hub>,
    pub private: Arc<crate::private::PrivateRuns>,
    pub app_data: std::path::PathBuf,
    pub scheduler_lock: Mutex<()>,
    pub token: String,
    pub provider: String,
    pub model: String,
    pub active_run: Mutex<Option<String>>,
    pub idempotency: Mutex<HashMap<String, String>>,
    pub approval_keys: Mutex<HashMap<String, String>>,
    pub decision_nonces: Mutex<HashMap<String, i128>>,
    pub pairing: crate::push::PairingSessions,
    pub port: u16,
    pub push_keys: Mutex<HashMap<String, String>>,
    pub rule_keys: Mutex<HashMap<String, String>>,
    pub bot_keys: Mutex<HashMap<String, String>>,
    pub cap_writes: Mutex<HashMap<String, crate::json::Json>>,
    pub subscriptions: crate::subscription::flow::SignInFlow,
    pub voice: Arc<crate::voice::VoiceService>,
    pub media: Arc<crate::media::MediaService>,
    pub studio: Arc<crate::studio::StudioService>,
    /// The agent tool bridge. Kept here rather than read through `supervisor`
    /// because starting a run holds that lock for the whole `session/new`, which
    /// is exactly when the bridge process connects.
    pub agent_bridge: Arc<crate::agent_bridge::Registry>,
    pub agent_gate: Arc<crate::policy::PolicyGate>,
    pub skills_sessions: Arc<Mutex<HashMap<String, crate::skills::SkillSession>>>,
    pub mcp: Arc<crate::mcp::McpRegistry>,
    pub stop: AtomicBool,
    pub vault: Result<Arc<crate::vault::Vault>, String>,
}

impl Channel {
    pub fn start(supervisor: Supervisor, config: ChannelConfig) -> io::Result<Self> {
        let app_data = supervisor.app_data();
        let store = supervisor.store();
        let agent_gate = supervisor.policy();
        let agent_bridge = supervisor.bridge_registry();
        let policy = agent_gate.snapshot();
        let private = supervisor.private_runs();
        let (hub, ingest) = build_ingest(&supervisor, &store, &private);
        let services = services::build_services(&app_data, &policy, &store);
        let listener = std::net::TcpListener::bind(("127.0.0.1", config.port))?;
        let addr = listener.local_addr()?;
        crate::agent_bridge::publish_address(&app_data, addr.port())?;
        let state = Arc::new(ChannelState {
            supervisor: Arc::new(Mutex::new(supervisor)),
            store,
            policy,
            config_cache: crate::provider::config_cache::ConfigCache::default(),
            ingest,
            hub: Arc::clone(&hub),
            private,
            app_data: app_data.to_path_buf(),
            scheduler_lock: Mutex::new(()),
            token: config.token,
            provider: config.provider,
            model: config.model,
            active_run: Mutex::new(None),
            idempotency: Mutex::new(HashMap::new()),
            approval_keys: Mutex::new(HashMap::new()),
            decision_nonces: Mutex::new(HashMap::new()),
            pairing: crate::push::PairingSessions::new(),
            port: addr.port(),
            push_keys: Mutex::new(HashMap::new()),
            rule_keys: Mutex::new(HashMap::new()),
            bot_keys: Mutex::new(HashMap::new()),
            cap_writes: Mutex::new(HashMap::new()),
            subscriptions: crate::subscription::flow::SignInFlow::new(),
            voice: Arc::clone(&services.voice),
            media: Arc::clone(&services.media),
            studio: Arc::clone(&services.studio),
            agent_bridge,
            agent_gate,
            skills_sessions: Arc::new(Mutex::new(HashMap::new())),
            mcp: Arc::clone(&services.mcp),
            stop: AtomicBool::new(false),
            vault: services.vault,
        });
        attach_voice(&state);
        spawn_account_refresh(&state);
        let workers = crate::channels::spawn(Arc::clone(&state), &app_data)?;
        let hub_thread = hub.start();
        let server_thread = server::spawn(Arc::clone(&state), listener);
        Ok(Self {
            state,
            addr,
            server: Some(server_thread),
            hub: Some(hub_thread),
            scheduler: None,
            workers,
        })
    }

    pub fn start_scheduler(&mut self) -> io::Result<()> {
        if self.scheduler.is_some() {
            return Ok(());
        }
        self.scheduler = Some(crate::scheduler::spawn(Arc::clone(&self.state)));
        Ok(())
    }

    pub fn scheduler_tick(&self, now: &str) -> Result<crate::json::Json, String> {
        crate::scheduler::tick(&self.state, now)
    }

    pub fn scheduler_email(
        &self,
        sender: &str,
        subject: &str,
        message_id: &str,
        now: &str,
    ) -> Result<crate::json::Json, String> {
        crate::scheduler::email_arrived(&self.state, sender, subject, message_id, now)
    }

    pub fn store(&self) -> Result<Arc<crate::store::Store>, String> {
        Ok(Arc::clone(&self.state.store))
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn shutdown(&self) {
        self.state.request_stop();
        self.state.mcp.shutdown();
        self.state.voice.shutdown();
        self.state.media.shutdown();
    }

    pub fn wait(mut self) {
        if let Some(handle) = self.server.take() {
            let _ = handle.join();
        }
        self.state.mcp.shutdown();
        self.state.voice.shutdown();
        self.state.media.shutdown();
        self.state.hub.stop();
        if let Some(handle) = self.hub.take() {
            let _ = handle.join();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
        if let Some(handle) = self.scheduler.take() {
            let _ = handle.join();
        }
        if let Err(error) = self.state.store.sync() {
            eprintln!("hutch channel: cannot sync the transcript store on shutdown: {error}");
        }
    }
}

impl ChannelState {
    pub fn active_run(&self) -> Option<String> {
        let mut active = lock(&self.active_run);
        let run_id = active.clone()?;
        if self.private.is_private(&run_id) {
            if self.private.is_terminal(&run_id) {
                *active = None;
                return None;
            }
            return Some(run_id);
        }
        let terminal = self
            .store
            .run(&run_id)
            .ok()
            .flatten()
            .map(|detail| detail.run.terminal)
            .unwrap_or(true);
        if terminal {
            *active = None;
            return None;
        }
        Some(run_id)
    }

    pub fn set_active(&self, run_id: &str) {
        *lock(&self.active_run) = Some(run_id.to_string());
    }

    pub fn clear_active(&self, run_id: &str) {
        let mut active = lock(&self.active_run);
        if active.as_deref() == Some(run_id) {
            *active = None;
        }
    }

    pub(crate) fn scheduler_guard(&self) -> std::sync::MutexGuard<'_, ()> {
        lock(&self.scheduler_lock)
    }

    pub fn run_terminal(&self, run_id: &str) -> bool {
        if self.private.is_private(run_id) {
            return self.private.is_terminal(run_id);
        }
        self.store
            .run(run_id)
            .ok()
            .flatten()
            .is_some_and(|detail| detail.run.terminal)
    }

    /// Signal every daemon loop and wake the blocking accept thread so the
    /// channel shuts down promptly without a poll interval.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.mcp.close_all();
        self.hub.stop();
        self.private.wake();
        self.studio.notify_changed();
        self.wake_accept();
    }

    fn wake_accept(&self) {
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn build_ingest(
    supervisor: &Supervisor,
    store: &Arc<crate::store::Store>,
    private: &Arc<crate::private::PrivateRuns>,
) -> (Arc<hub::Hub>, Arc<ingest::Ingest>) {
    let hub = Arc::new(hub::Hub::new(Arc::clone(store)));
    let ingest = Arc::new(ingest::Ingest::new_with_private(
        Arc::clone(store),
        Arc::clone(private),
        supervisor.persistent_registry(),
        supervisor.scrubber(),
    ));
    let ingress = Arc::clone(&ingest);
    supervisor.set_inbound_observer(Some(Arc::new(move |line| ingress.observe_line(line))));
    (hub, ingest)
}

fn attach_voice(state: &Arc<ChannelState>) {
    let store = &state.store;
    let ingest = &state.ingest;
    state.voice.attach_runs(Arc::new(voice::ChannelVoiceRuns {
        state: Arc::downgrade(state),
    }));
    let weak_text = Arc::downgrade(&state.voice);
    let weak_ended = weak_text.clone();
    ingest.set_voice_observer(Some(ingest::IngestVoiceObserver {
        text: Arc::new(move |run_id, text| {
            if let Some(service) = weak_text.upgrade() {
                service.on_assistant_text(run_id, text);
            }
        }),
        ended: Arc::new(move |run_id| {
            if let Some(service) = weak_ended.upgrade() {
                service.on_run_ended(run_id);
            }
        }),
    }));
    let weak_store = Arc::downgrade(&state.voice);
    store.on_append(Arc::new(move |record| {
        if record.get("type").and_then(crate::json::Json::as_str) == Some("run.ended")
            && let Some(run_id) = record.get("run_id").and_then(crate::json::Json::as_str)
            && let Some(service) = weak_store.upgrade()
        {
            let failure = voice::extract_run_failure(record);
            service.on_run_ended_with_error(
                run_id,
                failure
                    .as_ref()
                    .map(|(code, msg)| (code.as_str(), msg.as_str())),
            );
        }
    }));
}

fn spawn_account_refresh(state: &Arc<ChannelState>) {
    let weak: Weak<ChannelState> = Arc::downgrade(state);
    let _ = std::thread::Builder::new()
        .name("hutch-account-refresh".to_string())
        .spawn(move || {
            loop {
                for _ in 0..crate::account::REFRESH_INTERVAL_SECONDS {
                    let Some(strong) = weak.upgrade() else {
                        return;
                    };
                    if strong.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    drop(strong);
                    std::thread::sleep(Duration::from_secs(1));
                }
                let Some(strong) = weak.upgrade() else {
                    return;
                };
                if strong.stop.load(Ordering::SeqCst) {
                    return;
                }
                let push = {
                    let supervisor = lock(&strong.supervisor);
                    supervisor.push()
                };
                if matches!(push.account().current_link(), Ok(Some(_))) {
                    let _ = push.refresh_account();
                }
                drop(strong);
            }
        });
}
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
