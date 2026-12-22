//! Push delivery worker: relay path for subscribed devices, direct FCM
//! otherwise, with lazy FCM credential resolution so the relay path holds no
//! Apple or Google credential.

use crate::policy::Approval;

use super::fcm::{SendFailure, ServiceAccount};
use super::notice::ApprovalNotice;
use super::registry::Device;
use super::service::PushService;

impl PushService {
    pub(super) fn deliver(&self, notice: &ApprovalNotice, devices: &[Device]) {
        if notice.approval_id.starts_with("private-approval-") {
            return;
        }
        let mut account: Option<Result<ServiceAccount, String>> = None;
        for device in devices {
            if !self.is_current(&device.id) {
                continue;
            }
            let subscription = match self.inner.relay_store.by_device(&device.id) {
                Ok(subscription) => subscription,
                Err(error) => {
                    self.log_error(&error.to_string());
                    None
                }
            };
            let result = match subscription {
                Some(subscription) => self.send_relay(&subscription, notice),
                None => self.send_direct(device, notice, &mut account),
            };
            if let Err(failure) = result {
                self.log_error(&failure);
            }
        }
    }

    fn send_direct(
        &self,
        device: &Device,
        notice: &ApprovalNotice,
        account: &mut Option<Result<ServiceAccount, String>>,
    ) -> Result<(), String> {
        if account.is_none() {
            *account = Some(self.inner.fcm.account());
        }
        let resolved = match account.as_ref().expect("account set") {
            Ok(value) => value.clone(),
            Err(message) => return Err(message.clone()),
        };
        self.send_to_device(&resolved, device, notice)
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

    pub(super) fn bot_for(&self, approval: &Approval) -> String {
        if approval.is_proof() {
            return "proof".to_string();
        }
        match self.inner.store.run(&approval.run_id) {
            Ok(Some(detail)) => detail.run.bot_id,
            _ => "unknown".to_string(),
        }
    }

    pub(super) fn log_error(&self, message: &str) {
        eprintln!("hutch push: {message}");
    }
}
