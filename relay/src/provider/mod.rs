//! Provider dispatch: open the sealed claims, match the configured app and
//! environment, and forward the opaque ciphertext to FCM or APNs.

pub mod apns;
pub mod fcm;
mod fcm_message;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::client::HttpTransport;
use crate::config::RuntimeConfig;
use crate::jwt::RsaSigner;
use crate::metrics::PushOutcome;
use crate::seal::RoutingClaims;

/// Forwarding metadata from the daemon's Web Push request headers.
#[derive(Clone, Debug)]
pub struct PushMeta {
    pub topic: Option<String>,
    pub ttl_seconds: u64,
}

pub struct Providers {
    fcm: Option<fcm::FcmClient>,
    apns: Option<apns::ApnsClient>,
}

impl Providers {
    pub fn build(
        config: &RuntimeConfig,
        transport: Arc<dyn HttpTransport>,
        signer: Arc<dyn RsaSigner>,
    ) -> Result<Self, String> {
        let fcm = config.fcm.as_ref().map(|fcm_config| {
            fcm::FcmClient::new(fcm_config.clone(), Arc::clone(&transport), signer)
        });
        let apns = config
            .apns
            .as_ref()
            .map(|apns_config| apns::ApnsClient::new(apns_config.clone(), Arc::clone(&transport)));
        Ok(Self { fcm, apns })
    }

    /// True when at least one provider is ready to attempt delivery.
    pub fn ready(&self) -> bool {
        self.fcm.is_some() || self.apns.is_some()
    }

    pub fn send(
        &self,
        claims: &RoutingClaims,
        ciphertext: &[u8],
        meta: &PushMeta,
    ) -> Result<PushOutcome, String> {
        match claims.provider.as_str() {
            "fcm" => self.send_fcm(claims, ciphertext, meta),
            "apns" => self.send_apns(claims, ciphertext, meta),
            _ => Ok(PushOutcome::Failed),
        }
    }

    fn send_fcm(
        &self,
        claims: &RoutingClaims,
        ciphertext: &[u8],
        meta: &PushMeta,
    ) -> Result<PushOutcome, String> {
        let client = self
            .fcm
            .as_ref()
            .ok_or_else(|| "FCM is not configured".to_string())?;
        let config = client.config();
        if config.app != claims.app || config.environment != claims.environment {
            return Ok(PushOutcome::Failed);
        }
        client.send(claims, ciphertext, meta)
    }

    fn send_apns(
        &self,
        claims: &RoutingClaims,
        ciphertext: &[u8],
        meta: &PushMeta,
    ) -> Result<PushOutcome, String> {
        let client = self
            .apns
            .as_ref()
            .ok_or_else(|| "APNs is not configured".to_string())?;
        let config = client.config();
        if config.app != claims.app || config.environment != claims.environment {
            return Ok(PushOutcome::Failed);
        }
        client.send(claims, ciphertext, meta)
    }
}

pub fn now_epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
