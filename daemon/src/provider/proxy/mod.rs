use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::policy::snapshot::PolicySnapshot;
use crate::provider::Router;
use crate::provider::credentials::{CredentialStore, SystemCredentials};
use crate::provider::http::{HttpTransport, SystemHttp};
use crate::provider::routing::PinnedRoute;
use crate::store::Store;

mod http;
mod server;

#[derive(Clone, Debug)]
pub struct ActiveRun {
    pub run_id: String,
    pub bot_id: String,
    pub conversation_id: String,
    pub pinned: Option<PinnedRoute>,
    pub persistent: bool,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
pub struct ProxyAttribution {
    active: Mutex<Option<ActiveRun>>,
}

impl ProxyAttribution {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self, run_id: &str, bot_id: &str) {
        self.set_with_mode(run_id, bot_id, false);
    }

    pub fn set_with_mode(&self, run_id: &str, bot_id: &str, persistent: bool) {
        *lock(&self.active) = Some(ActiveRun {
            run_id: run_id.to_string(),
            bot_id: bot_id.to_string(),
            conversation_id: run_id.to_string(),
            pinned: None,
            persistent,
            cancel: Arc::new(AtomicBool::new(false)),
        });
    }

    /// Bind the run to a stable conversation identity (for example a coding
    /// chat id) so plan-route session headers stay stable across runs in the
    /// same conversation and differ across conversations.
    pub fn set_conversation(&self, run_id: &str, bot_id: &str, conversation_id: &str) {
        *lock(&self.active) = Some(ActiveRun {
            run_id: run_id.to_string(),
            bot_id: bot_id.to_string(),
            conversation_id: conversation_id.to_string(),
            pinned: None,
            persistent: false,
            cancel: Arc::new(AtomicBool::new(false)),
        });
    }

    pub fn set_private(&self, run_id: &str, bot_id: &str, pinned: PinnedRoute) {
        *lock(&self.active) = Some(ActiveRun {
            run_id: run_id.to_string(),
            bot_id: bot_id.to_string(),
            conversation_id: run_id.to_string(),
            pinned: Some(pinned),
            persistent: false,
            cancel: Arc::new(AtomicBool::new(false)),
        });
    }

    pub fn cancel(&self, run_id: &str) {
        if let Some(active) = lock(&self.active).as_ref()
            && active.run_id == run_id
        {
            active.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn clear(&self) {
        *lock(&self.active) = None;
    }

    pub fn current(&self) -> Option<ActiveRun> {
        lock(&self.active).clone()
    }
}

pub struct ProxyServer {
    base_url: String,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl ProxyServer {
    pub fn start(
        app_data: PathBuf,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        attribution: Arc<ProxyAttribution>,
        port: Option<u16>,
    ) -> Result<Self, String> {
        let policy = PolicySnapshot::load(&app_data);
        Self::start_with_policy(
            app_data,
            store,
            transport,
            credentials,
            attribution,
            port,
            policy,
        )
    }

    pub(crate) fn start_with_policy(
        app_data: PathBuf,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        attribution: Arc<ProxyAttribution>,
        port: Option<u16>,
        policy: Arc<PolicySnapshot>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port.unwrap_or(0)))
            .map_err(|error| format!("cannot bind loopback listener: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("cannot read listener address: {error}"))?;
        if !addr.ip().is_loopback() {
            return Err(format!(
                "proxy listener must be loopback, got {}",
                addr.ip()
            ));
        }
        let router = Arc::new(Router::with_policy(
            app_data,
            store,
            transport,
            credentials,
            policy,
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = server::spawn(listener, router, attribution, Arc::clone(&stop));
        Ok(Self {
            base_url: format!("http://127.0.0.1:{}/v1", addr.port()),
            addr,
            stop,
            handle: Mutex::new(Some(handle)),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.addr);
        if let Some(handle) = lock(&self.handle).take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ProxyServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn system_http() -> Arc<dyn HttpTransport> {
    Arc::new(SystemHttp)
}

pub fn system_credentials() -> Arc<dyn CredentialStore> {
    Arc::new(SystemCredentials::new())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
