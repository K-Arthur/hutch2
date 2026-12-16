//! Push delivery for parked approvals (S3.1).
//!
//! Android is built in this pass: the proof app registers its FCM token over
//! the loopback channel, a non-private approval park sends an FCM HTTP v1
//! message, and the notification's phone decision comes back through C1.
//! iOS/APNs registration and sending wait for a Mac; the platform dispatch in
//! `service.rs` is the attach point. Private approvals never enter this module's
//! send path.

mod account;
mod fcm;
mod notice;
mod registry;
mod registry_file;
mod service;
mod signer;
#[cfg(test)]
mod tests;

pub use notice::{ApprovalNotice, CHANNEL_ID};
pub use registry::{DeviceError, DeviceView};
pub use service::PushService;

/// Credential reference for the Firebase service-account JSON key. The value is
/// a keychain or `env:` reference, never the key itself; the key lives in the
/// OS keychain or the process environment (S3.1).
pub fn default_credential_reference() -> String {
    if let Ok(value) = std::env::var("HUTCH_FCM_CREDENTIAL") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "env:HUTCH_FCM_SERVICE_ACCOUNT".to_string()
}
