//! Relay subscription methods on `PushService`: registration, verification
//! and encrypted content-free delivery through the forwarder endpoint.

use hutch_push_crypto::content::{ContentFreePayload, collapse_topic, encode_payload};
use hutch_push_crypto::web_push::encrypt;

use crate::time::now_rfc3339;

use super::notice::ApprovalNotice;
use super::relay_client::RelayPushResult;
use super::relay_store::RelaySubscription;
use super::relay_support::{
    RelayRegisterError, SubscriptionDraft, build_subscription, new_subscription_id,
    normalize_public_key, normalize_secret, ttl_seconds,
};
use super::service::PushService;
use crate::account::AccountError;

impl PushService {
    pub fn relay_subscription(&self, device_id: &str) -> Result<Option<RelaySubscription>, String> {
        self.inner
            .relay_store
            .by_device(device_id)
            .map_err(|error| error.to_string())
    }

    /// Register a relay subscription for a paired phone and mint its endpoint.
    pub fn register_relay_subscription(
        &self,
        device_id: &str,
        device_public_key: &str,
        auth_secret: &str,
    ) -> Result<RelaySubscription, RelayRegisterError> {
        let public_key = normalize_public_key(device_public_key)?;
        let secret = normalize_secret(auth_secret)?;
        let (device, provider) = self.paired_device(device_id)?;
        let (link, _entitlement) = self.inner.account.require_relay().map_err(account_error)?;
        let name = device
            .device_name
            .clone()
            .unwrap_or_else(|| "Paired phone".to_string());
        self.inner
            .account
            .register_phone(&link, &device.id, &name)
            .map_err(account_error)?;
        let settings = self
            .inner
            .relay
            .settings()
            .ok_or(RelayRegisterError::RelayNotConfigured)?;
        let subscription_id = new_subscription_id()?;
        let registration = self
            .inner
            .relay
            .register(provider, &subscription_id, &device.token)
            .map_err(RelayRegisterError::RelayUnavailable)?;
        let subscription = build_subscription(SubscriptionDraft {
            id: subscription_id,
            device_id: device.id,
            provider: provider.to_string(),
            app: settings.app.clone(),
            environment: settings.environment.clone(),
            endpoint: registration.endpoint,
            public_key,
            secret,
        });
        self.inner
            .relay_store
            .upsert(subscription)
            .map_err(|error| RelayRegisterError::StoreUnavailable(error.to_string()))
    }

    fn paired_device(
        &self,
        device_id: &str,
    ) -> Result<(super::registry::Device, &'static str), RelayRegisterError> {
        let device = self
            .inner
            .registry
            .device(device_id)
            .map_err(RelayRegisterError::StoreUnavailable)?
            .ok_or_else(|| RelayRegisterError::DeviceNotFound("no such push device".to_string()))?;
        if !device.is_paired() {
            return Err(RelayRegisterError::DeviceNotPaired(
                "only a phone paired through S3.2 can register a relay subscription".to_string(),
            ));
        }
        let provider = match device.platform.as_str() {
            "android" => "fcm",
            "ios" => "apns",
            _ => {
                return Err(RelayRegisterError::DeviceNotPaired(
                    "the device platform cannot register a relay subscription".to_string(),
                ));
            }
        };
        Ok((device, provider))
    }

    /// Mark a subscription set up after the phone decrypts its test push.
    pub fn verify_relay_subscription(
        &self,
        subscription_id: &str,
    ) -> Result<Option<RelaySubscription>, RelayRegisterError> {
        self.inner
            .relay_store
            .verify(subscription_id)
            .map_err(|error| RelayRegisterError::StoreUnavailable(error.to_string()))
    }

    pub(super) fn send_relay(
        &self,
        subscription: &RelaySubscription,
        notice: &ApprovalNotice,
    ) -> Result<(), String> {
        let (entitlement, checked_at) = self
            .inner
            .account
            .cached_with_age()
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Relay and Sync is stopped; no relay push was sent".to_string())?;
        if crate::account::now_unix().saturating_sub(checked_at)
            > crate::account::MAX_CACHED_AGE_SECONDS
        {
            return Err("the relay entitlement cache is stale; no relay push was sent".to_string());
        }
        if !entitlement.relay_enabled {
            return Err("Relay and Sync is stopped; no relay push was sent".to_string());
        }
        let (ciphertext, topic, ttl) = encrypted_push(subscription, notice)?;
        match self
            .inner
            .relay
            .push(&subscription.endpoint, &ciphertext, &topic, ttl)
        {
            RelayPushResult::Ok => {
                if let Err(error) = self.inner.relay_store.touch(&subscription.id) {
                    self.log_error(&error.to_string());
                }
                Ok(())
            }
            RelayPushResult::Gone => {
                if let Err(error) = self.inner.relay_store.remove(&subscription.id) {
                    self.log_error(&error.to_string());
                }
                Err(format!(
                    "the relay reported device {} gone; pruned the subscription",
                    subscription.device_id
                ))
            }
            RelayPushResult::Failed(message) => Err(format!(
                "relay delivery to device {} failed: {message}",
                subscription.device_id
            )),
        }
    }
}

fn account_error(error: AccountError) -> RelayRegisterError {
    let (code, status) = super::service::PushService::account_error_code(&error);
    RelayRegisterError::Account {
        code,
        status,
        message: error.to_string(),
    }
}

fn encrypted_push(
    subscription: &RelaySubscription,
    notice: &ApprovalNotice,
) -> Result<(Vec<u8>, String, u64), String> {
    let secret = subscription.secret_bytes()?;
    let public_key = subscription.public_key_bytes()?;
    let issued_at = if notice.requested_at.is_empty() {
        now_rfc3339()
    } else {
        notice.requested_at.clone()
    };
    let payload = ContentFreePayload::approval(
        &secret,
        &notice.approval_id,
        &notice.run_id,
        &issued_at,
        Some(&notice.expires_at),
    );
    let padded = encode_payload(&payload)?;
    let ciphertext = encrypt(&public_key, &secret, &padded)?;
    let topic = collapse_topic(&secret, &notice.approval_id);
    Ok((ciphertext, topic, ttl_seconds(&notice.expires_at)))
}
