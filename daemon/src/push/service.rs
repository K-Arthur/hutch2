//! The push service: device registration, worker-thread delivery and the
//! private-run exclusion.
//!
//! Delivery is asynchronous so a slow or failing FCM call never blocks the
//! policy park path; failures are logged without tokens, keys or message
//! bodies. Empty registries short-circuit before credential resolution.

use std::path::Path;
use std::sync::Arc;

use crate::policy::Approval;
use crate::provider::{CredentialStore, HttpTransport};
use crate::store::Store;

use super::device_view::DeviceView;
use super::fcm::{FcmClient, SendFailure, ServiceAccount};
use super::notice::ApprovalNotice;
use super::registry::{Device, DeviceError, DeviceRegistry};
use super::signer::{JwtSigner, OpenSslSigner};

#[derive(Clone)]
pub struct PushService {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<Store>,
    registry: DeviceRegistry,
    fcm: FcmClient,
}

impl PushService {
    pub fn new(
        app_data: &Path,
        store: Arc<Store>,
        transport: Arc<dyn HttpTransport>,
        credentials: Arc<dyn CredentialStore>,
        reference: String,
    ) -> Self {
        Self::with_signer(
            app_data,
            store,
            transport,
            credentials,
            reference,
            Arc::new(OpenSslSigner),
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
        Self {
            inner: Arc::new(Inner {
                store,
                registry: DeviceRegistry::open(app_data),
                fcm: FcmClient::new(transport, signer, credentials, reference),
            }),
        }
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

    fn deliver(&self, notice: &ApprovalNotice, devices: &[Device]) {
        if notice.approval_id.starts_with("private-approval-") {
            return;
        }
        let account = match self.inner.fcm.account() {
            Ok(account) => account,
            Err(message) => {
                self.log_error(&message);
                return;
            }
        };
        for device in devices {
            if !self.is_current(&device.id) {
                continue;
            }
            if let Err(failure) = self.send_to_device(&account, device, notice) {
                self.log_error(&failure);
            }
        }
    }

    fn send_to_device(
        &self,
        account: &ServiceAccount,
        device: &Device,
        notice: &ApprovalNotice,
    ) -> Result<(), String> {
        match device.platform.as_str() {
            "android" => self.send_android(account, device, notice),
            // APNs attach point: when a Mac is available, an "ios" arm builds
            // the same ApprovalNotice as an APNs payload and authenticates
            // with the Apple key; registration accepts platform "ios" then too.
            other => Err(format!(
                "push platform {other} is not built in this pass (device {})",
                device.id
            )),
        }
    }

    fn send_android(
        &self,
        account: &ServiceAccount,
        device: &Device,
        notice: &ApprovalNotice,
    ) -> Result<(), String> {
        match self.inner.fcm.send(account, &device.token, notice) {
            Ok(()) => Ok(()),
            Err(SendFailure::Unregistered) => {
                if let Err(error) = self.inner.registry.remove(&device.id) {
                    self.log_error(&error);
                }
                Err(format!(
                    "FCM reported device {} as unregistered; removed it",
                    device.id
                ))
            }
            Err(SendFailure::Other(message)) => Err(format!(
                "delivery to device {} failed: {message}",
                device.id
            )),
        }
    }

    /// Re-check the live registry before every send so an unpaired phone
    /// receives no push even if a worker snapshot predates the removal.
    fn is_current(&self, id: &str) -> bool {
        matches!(self.inner.registry.device(id), Ok(Some(_)))
    }

    fn bot_for(&self, approval: &Approval) -> String {
        if approval.is_proof() {
            return "proof".to_string();
        }
        match self.inner.store.run(&approval.run_id) {
            Ok(Some(detail)) => detail.run.bot_id,
            _ => "unknown".to_string(),
        }
    }

    fn log_error(&self, message: &str) {
        eprintln!("hutch push: {message}");
    }
}

fn is_private(approval: &Approval) -> bool {
    approval.id.starts_with("private-approval-") || approval.run_id.starts_with("private-")
}
