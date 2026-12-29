//! The daemon-owned mail service. Every credential stays in the keychain via
//! the allowlisted `mail_credential.*` operations; every provider call is made
//! from here; clients only ever see daemon JSON.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::provider::credentials::CredentialStore;
use crate::provider::{HttpTransport, SystemHttp};
use crate::scrub::SecretScrubber;
use crate::store::Store;

use super::events::MailEvents;
use super::oauth::OAuthAttempts;

pub struct MailService {
    pub(crate) app_data: PathBuf,
    pub(crate) store: Arc<Store>,
    pub(crate) gate: Arc<PolicyGate>,
    pub(crate) credentials: Arc<dyn CredentialStore>,
    pub(crate) transport: Arc<dyn HttpTransport>,
    pub(crate) scrubber: SecretScrubber,
    pub(crate) events: MailEvents,
    pub(crate) oauth: OAuthAttempts,
    pub(crate) stop: Arc<AtomicBool>,
    store_lock: Mutex<()>,
    refresh_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    send_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    idempotency: Mutex<HashMap<String, Json>>,
}

impl MailService {
    pub fn new(
        app_data: PathBuf,
        store: Arc<Store>,
        gate: Arc<PolicyGate>,
        credentials: Arc<dyn CredentialStore>,
        transport: Arc<dyn HttpTransport>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        let scrubber = SecretScrubber::new(app_data.clone(), Arc::clone(&credentials));
        Self {
            app_data,
            store,
            gate,
            credentials,
            transport,
            scrubber,
            events: MailEvents::new(),
            oauth: OAuthAttempts::new(),
            stop,
            store_lock: Mutex::new(()),
            refresh_locks: Mutex::new(HashMap::new()),
            send_locks: Mutex::new(HashMap::new()),
            idempotency: Mutex::new(HashMap::new()),
        }
    }

    /// Production constructor using the system HTTP transport.
    pub fn with_system_transport(
        app_data: PathBuf,
        store: Arc<Store>,
        gate: Arc<PolicyGate>,
        credentials: Arc<dyn CredentialStore>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self::new(
            app_data,
            store,
            gate,
            credentials,
            Arc::new(SystemHttp),
            stop,
        )
    }

    pub(crate) fn lock_store(&self) -> MutexGuard<'_, ()> {
        self.store_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn refresh_lock(&self, account_id: &str) -> Arc<Mutex<()>> {
        self.lock_map(&self.refresh_locks, account_id)
    }

    pub(crate) fn send_lock(&self, key: &str) -> Arc<Mutex<()>> {
        self.lock_map(&self.send_locks, key)
    }

    fn lock_map(&self, map: &Mutex<HashMap<String, Arc<Mutex<()>>>>, key: &str) -> Arc<Mutex<()>> {
        let mut guard = map.lock().unwrap_or_else(|error| error.into_inner());
        Arc::clone(
            guard
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    pub fn scrub_text(&self, text: &str) -> String {
        self.scrubber.scrub_text(text)
    }

    pub fn emit(&self, kind: &str, data: Json) -> u64 {
        self.events.publish(kind, data)
    }

    /// Replay a mutation response for an Idempotency-Key, if it was saved.
    pub fn replay_idempotent(&self, key: Option<&str>) -> Option<Json> {
        let key = key?;
        self.idempotency
            .lock()
            .ok()
            .and_then(|map| map.get(key).cloned())
    }

    pub fn remember_idempotent(&self, key: Option<&str>, response: &Json) {
        let Some(key) = key else {
            return;
        };
        if let Ok(mut map) = self.idempotency.lock() {
            if map.len() > 1024 {
                map.clear();
            }
            map.insert(key.to_string(), response.clone());
        }
    }

    pub fn workspace(&self) -> PathBuf {
        self.gate.files().workspace.clone()
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::SeqCst)
    }
}
