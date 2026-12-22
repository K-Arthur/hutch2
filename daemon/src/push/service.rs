//! The push service: device registration, worker-thread delivery and the
//! private-run exclusion. Delivery is asynchronous so a slow or failing push
//! call never blocks the policy park path; failures are logged without tokens,
//! keys or message bodies. A paired device with a relay subscription receives
//! the encrypted, content-free payload through the forwarder endpoint with no
//! Apple or Google credential here.

use std::path::Path;
use std::sync::Arc;

use crate::policy::Approval;
use crate::provider::{CredentialStore, HttpTransport};
use crate::store::Store;

use super::device_view::DeviceView;
use super::fcm::FcmClient;
use super::notice::ApprovalNotice;
use super::registry::{Device, DeviceError, DeviceRegistry};
use super::relay_client::{RelayClient, RelaySettings};
use super::relay_store::RelaySubscriptionStore;
use super::signer::{JwtSigner, OpenSslSigner};
use crate::account::{AccountError, AccountStore};

#[derive(Clone)]
pub struct PushService {
    pub(super) inner: Arc<Inner>,
}

pub(super) struct Inner {
    pub(super) store: Arc<Store>,
    pub(super) registry: DeviceRegistry,
    pub(super) fcm: FcmClient,
    pub(super) relay_store: RelaySubscriptionStore,
    pub(super) relay: RelayClient,
    pub(super) account: AccountStore,
}

impl PushService {
    pub fn new(
        app_data: &Path,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        reference: String,
    ) -> Self {
        Self::with_relay_settings(
            app_data,
            store,
            transport,
            credentials,
            reference,
            Arc::new(OpenSslSigner),
            RelaySettings::from_app_data(app_data),
        )
    }

    pub fn with_signer(
        app_data: &Path,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        reference: String,
        signer: Arc<dyn JwtSigner>,
    ) -> Self {
        Self::with_relay_settings(
            app_data,
            store,
            transport,
            credentials,
            reference,
            signer,
            RelaySettings::from_app_data(app_data),
        )
    }

    pub fn with_relay_settings(
        app_data: &Path,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        reference: String,
        signer: Arc<dyn JwtSigner>,
        relay_settings: Option<RelaySettings>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                registry: DeviceRegistry::open(app_data),
                fcm: FcmClient::new(transport.clone(), signer, credentials, reference),
                relay_store: RelaySubscriptionStore::open(app_data),
                relay: RelayClient::new(transport, relay_settings),
                account: AccountStore::open(app_data),
            }),
        }
    }

    pub fn account(&self) -> AccountStore {
        self.inner.account.clone()
    }

    pub fn account_view(&self) -> crate::json::Json {
        self.inner.account.view()
    }

    /// Refresh entitlement; a lapsed account drops its relay registrations.
    pub fn refresh_account(&self) -> Result<crate::json::Json, String> {
        let view = self
            .inner
            .account
            .refresh()
            .map_err(|error| error.to_string())?;
        let active = self
            .inner
            .account
            .cached()
            .map_err(|error| error.to_string())?
            .is_some_and(|entitlement| entitlement.relay_enabled);
        if !active && let Err(error) = self.clear_relay_subscriptions() {
            self.log_error(&error.to_string());
        }
        Ok(view)
    }

    pub fn link_account(
        &self,
        base_url: &str,
        account_id: &str,
        account_token: &str,
        device_id: Option<&str>,
        sync_key: Option<&str>,
    ) -> Result<crate::json::Json, String> {
        let view = self
            .inner
            .account
            .link_account(base_url, account_id, account_token, device_id, sync_key)
            .map_err(|error| error.to_string())?;
        let active = self
            .inner
            .account
            .cached()
            .map_err(|error| error.to_string())?
            .is_some_and(|entitlement| entitlement.relay_enabled);
        if !active && let Err(error) = self.clear_relay_subscriptions() {
            self.log_error(&error.to_string());
        }
        Ok(view)
    }

    pub fn sync_push(&self) -> Result<crate::json::Json, String> {
        self.inner
            .account
            .sync_push()
            .map_err(|error| error.to_string())
    }

    pub fn sync_pull(&self) -> Result<crate::json::Json, String> {
        self.inner
            .account
            .sync_pull()
            .map_err(|error| error.to_string())
    }

    pub fn clear_relay_subscriptions(&self) -> Result<usize, String> {
        self.inner
            .relay_store
            .clear()
            .map_err(|error| error.to_string())
    }

    pub fn account_error_code(error: &AccountError) -> (&'static str, u16) {
        (
            match error {
                AccountError::NotLinked | AccountError::Required(_) => "account_required",
                AccountError::Inactive(_) => "subscription_inactive",
                AccountError::HouseholdLimit(_) => "household_limit_reached",
                AccountError::Invalid(_) => "invalid_account",
                AccountError::Unavailable(_) => "relay_unavailable",
                AccountError::Client { .. } => "account_error",
            },
            error.status(),
        )
    }

    pub fn register_device(&self, platform: &str, token: &str) -> Result<DeviceView, DeviceError> {
        self.inner.registry.register(platform, token)
    }

    pub fn pair_device(
        &self,
        platform: &str,
        token: &str,
        public_key: &str,
        device_name: &str,
    ) -> Result<DeviceView, DeviceError> {
        self.inner
            .registry
            .pair_device(platform, token, public_key, device_name)
    }

    pub fn devices(&self) -> Result<Vec<DeviceView>, DeviceError> {
        self.inner.registry.list()
    }

    pub fn paired_devices(&self) -> Result<Vec<DeviceView>, DeviceError> {
        self.inner.registry.paired()
    }

    pub fn remove_device(&self, id: &str) -> Result<bool, String> {
        self.inner.registry.remove(id)
    }

    pub fn device(&self, id: &str) -> Result<Option<Device>, String> {
        self.inner.registry.device(id)
    }

    /// Spawn a delivery for one parked approval. Private approvals are skipped
    /// here as well as in the policy layer: a private run never pushes. This
    /// method never blocks the caller and never returns a push failure to the
    /// approval path.
    pub fn notify_parked(&self, approval: &Approval) {
        if is_private(approval) {
            return;
        }
        let devices = match self.inner.registry.snapshot() {
            Ok(devices) => devices,
            Err(message) => {
                self.log_error(&message);
                return;
            }
        };
        if devices.is_empty() {
            return;
        }
        let notice = ApprovalNotice::new(approval, &self.bot_for(approval));
        let service = self.clone();
        let spawned = std::thread::Builder::new()
            .name("hutch-push".to_string())
            .spawn(move || service.deliver(&notice, &devices));
        if let Err(error) = spawned {
            self.log_error(&format!("cannot start the push worker: {error}"));
        }
    }
}

fn is_private(approval: &Approval) -> bool {
    approval.id.starts_with("private-approval-") || approval.run_id.starts_with("private-")
}
