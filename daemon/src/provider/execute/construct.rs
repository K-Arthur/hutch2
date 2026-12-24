use std::path::PathBuf;
use std::sync::Arc;

use crate::policy::snapshot::PolicySnapshot;
use crate::store::Store;

use super::super::config_cache::ConfigCache;
use super::super::context::ContextMemory;
use super::super::credentials::CredentialStore;
use super::super::http::HttpTransport;
use super::Router;

impl Router {
    pub fn new(
        app_data: impl Into<PathBuf>,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Self {
        let app_data = app_data.into();
        let policy = PolicySnapshot::load(&app_data);
        Self::assemble(app_data, store, transport, credentials, policy)
    }

    pub(crate) fn with_policy(
        app_data: impl Into<PathBuf>,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        policy: Arc<PolicySnapshot>,
    ) -> Self {
        Self::assemble(app_data.into(), store, transport, credentials, policy)
    }

    fn assemble(
        app_data: PathBuf,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        policy: Arc<PolicySnapshot>,
    ) -> Self {
        let scrubber =
            crate::scrub::SecretScrubber::new(app_data.clone(), Arc::clone(&credentials));
        Self {
            app_data,
            store,
            transport,
            credentials,
            scrubber,
            context: ContextMemory::new(),
            policy,
            config_cache: ConfigCache::default(),
            responses: crate::provider::responses::chain::ChainStore::new(),
        }
    }
}
