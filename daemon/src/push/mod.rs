//! Push delivery for parked approvals (S3.1) and phone pairing (S3.2).
//!
//! Android is built in this pass: the proof app registers its FCM token over
//! the loopback channel, pairs its Ed25519 device key through a short-lived
//! pairing session, and signs approval decisions. A non-private approval park
//! sends an FCM HTTP v1 message. iOS/APNs registration and sending wait for a
//! Mac; the platform dispatch in `service.rs` is the attach point. Private
//! approvals never enter this module's send path.

mod account;
mod delivery;
mod device_view;
mod fcm;
mod hex;
mod notice;
mod pairing;
mod pairing_events;
mod registry;
mod registry_file;
mod relay_client;
mod relay_registration;
mod relay_service;
mod relay_store;
mod relay_store_file;
mod relay_store_parse;
mod relay_support;
mod service;
pub(crate) mod signer;
mod signing;
#[cfg(test)]
mod tests;

pub use device_view::DeviceView;
pub use notice::{ApprovalNotice, CHANNEL_ID};
pub use pairing::{
    PAIRING_TTL_SECONDS, PairingError, PairingSessionView, PairingSessions, parse_qr_payload,
    qr_payload, qr_svg,
};
pub use pairing_events::{record_device_removed, record_paired, record_session_created};
pub use registry::{Device, DeviceError};
pub use relay_client::{RelayClient, RelayPushResult, RelaySettings};
pub use relay_registration::RelayRegistration;
pub use relay_store::{RelayStoreError, RelaySubscription, RelaySubscriptionStore};
pub use relay_support::RelayRegisterError;
pub use service::PushService;
pub use signing::{
    MAX_SKEW_MS, canonical_approval_message, check_timestamp, validate_nonce, verify_signature,
};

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
