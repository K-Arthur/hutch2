//! Background wiring the channel sets up at start: voice observers, the
//! account refresh loop and the conversation dispatcher.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{ChannelState, hub, ingest, lock, voice};

pub(super) fn attach_voice(state: &Arc<ChannelState>) {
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

pub(super) fn spawn_account_refresh(state: &Arc<ChannelState>) {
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

pub(super) fn start_conversations(state: &Arc<ChannelState>) -> std::io::Result<JoinHandle<()>> {
    let runner = Arc::new(super::conversation_runner::ChannelRunner {
        state: Arc::downgrade(state),
    });
    state
        .conversations
        .start(runner)
        .map_err(std::io::Error::other)
}

pub(super) struct StartContext {
    pub(super) supervisor: crate::supervisor::Supervisor,
    pub(super) config: super::ChannelConfig,
    pub(super) addr: std::net::SocketAddr,
    pub(super) listener: std::net::TcpListener,
    pub(super) app_data: std::path::PathBuf,
    pub(super) store: Arc<crate::store::Store>,
    pub(super) policy: Arc<crate::policy::snapshot::PolicySnapshot>,
    pub(super) private: Arc<crate::private::PrivateRuns>,
    pub(super) ingest: Arc<ingest::Ingest>,
    pub(super) hub: Arc<hub::Hub>,
    pub(super) agent_bridge: Arc<crate::agent_bridge::Registry>,
    pub(super) agent_gate: Arc<crate::policy::PolicyGate>,
    pub(super) services: super::services::ChannelServices,
    pub(super) coding: super::coding_workspace::CodingRoute,
    pub(super) stop: Arc<std::sync::atomic::AtomicBool>,
}

impl StartContext {
    pub(super) fn new(
        supervisor: crate::supervisor::Supervisor,
        config: super::ChannelConfig,
    ) -> std::io::Result<Self> {
        let app_data = supervisor.app_data();
        let store = supervisor.store();
        let agent_gate = supervisor.policy();
        let agent_bridge = supervisor.bridge_registry();
        let policy = agent_gate.snapshot();
        let private = supervisor.private_runs();
        let (hub, ingest) = build_ingest(&supervisor, &store, &private);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let services = super::services::build_services(
            &app_data,
            &policy,
            &store,
            Arc::clone(&agent_gate),
            Arc::clone(&stop),
            supervisor.credentials(),
        );
        let coding = super::coding_workspace::CodingRoute::new(supervisor.coding_workspace());
        let listener = std::net::TcpListener::bind(("127.0.0.1", config.port))?;
        let addr = listener.local_addr()?;
        crate::agent_bridge::publish_address(&app_data, addr.port())?;
        Ok(Self {
            supervisor,
            config,
            addr,
            listener,
            app_data,
            store,
            policy,
            private,
            ingest,
            hub,
            agent_bridge,
            agent_gate,
            services,
            coding,
            stop,
        })
    }
}

pub(super) fn build_ingest(
    supervisor: &crate::supervisor::Supervisor,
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
