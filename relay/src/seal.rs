//! Stateless endpoint sealing with XChaCha20-Poly1305 and multi-key rotation.
//!
//! The sealed endpoint carries every routing claim; the forwarder keeps no
//! subscription record. Key ids are part of the endpoint and AAD so a key's
//! bytes can never change behind an existing id.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

const VERSION: &str = "v1";
const AAD_PREFIX: &str = "hutch-relay-endpoint-v1:";
const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 24;
const MAX_TOKEN_LEN: usize = 8192;

/// The routing claims sealed into an endpoint URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingClaims {
    pub provider: String,
    pub app: String,
    pub environment: String,
    pub subscription_id: String,
    pub device_token: String,
    pub issued_at: u64,
}

impl RoutingClaims {
    /// Validate claim bounds before sealing or forwarding.
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.provider.as_str(), "fcm" | "apns") {
            return Err("the routing provider must be fcm or apns".to_string());
        }
        for (name, value, limit) in [
            ("app", self.app.as_str(), 128),
            ("environment", self.environment.as_str(), 32),
            ("subscription_id", self.subscription_id.as_str(), 128),
            ("device_token", self.device_token.as_str(), 4096),
        ] {
            if value.is_empty() || value.len() > limit {
                return Err(format!(
                    "routing claim {name} is outside the accepted range"
                ));
            }
            if !value
                .bytes()
                .all(|byte| (0x21..=0x7e).contains(&byte) && byte != b'/')
            {
                return Err(format!(
                    "routing claim {name} contains unsupported characters"
                ));
            }
        }
        if self.issued_at == 0 {
            return Err("routing claim issued_at is missing".to_string());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct SealKey {
    pub id: String,
    pub key: [u8; KEY_BYTES],
}

impl SealKey {
    pub fn parse(id: &str, encoded: &str) -> Result<Self, String> {
        validate_key_id(id)?;
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| "the seal key is not base64url".to_string())?;
        let key: [u8; KEY_BYTES] = bytes
            .try_into()
            .map_err(|_| "the seal key must be 32 bytes".to_string())?;
        Ok(Self {
            id: id.to_string(),
            key,
        })
    }
}

fn validate_key_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !ok {
        return Err("seal key ids must be 1-32 url-safe characters".to_string());
    }
    Ok(())
}

/// Multi-key sealer: one active key for minting, all configured keys for
/// opening. Duplicate ids are refused so bytes behind an id never change.
#[derive(Clone)]
pub struct Sealer {
    keys: Vec<SealKey>,
    active: String,
}

impl Sealer {
    pub fn new(keys: Vec<SealKey>, active: &str) -> Result<Self, String> {
        for (index, key) in keys.iter().enumerate() {
            if keys[..index].iter().any(|other| other.id == key.id) {
                return Err("seal key ids must be unique".to_string());
            }
        }
        if !keys.iter().any(|key| key.id == active) {
            return Err("the active seal key is not configured".to_string());
        }
        Ok(Self {
            keys,
            active: active.to_string(),
        })
    }

    pub fn active_key_id(&self) -> &str {
        &self.active
    }

    /// Seal routing claims into an opaque URL-safe endpoint token.
    pub fn seal(&self, claims: &RoutingClaims) -> Result<String, String> {
        claims.validate()?;
        let key = self
            .keys
            .iter()
            .find(|key| key.id == self.active)
            .ok_or_else(|| "the active seal key is missing".to_string())?;
        let plaintext = serde_json::to_vec(claims)
            .map_err(|error| format!("cannot encode the routing claims: {error}"))?;
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce)
            .map_err(|_| "the system random source is unavailable".to_string())?;
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&key.key));
        let aad = format!("{AAD_PREFIX}{}", key.id);
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "cannot seal the endpoint claims".to_string())?;
        let mut combined = Vec::with_capacity(NONCE_BYTES + ciphertext.len());
        combined.extend_from_slice(&nonce);
        combined.extend_from_slice(&ciphertext);
        Ok(format!(
            "{VERSION}.{}.{}",
            key.id,
            URL_SAFE_NO_PAD.encode(&combined)
        ))
    }

    /// Open an endpoint token using the key id it names; unknown ids fail.
    pub fn open(&self, token: &str) -> Result<RoutingClaims, String> {
        if token.is_empty() || token.len() > MAX_TOKEN_LEN {
            return Err("the endpoint token is outside the accepted range".to_string());
        }
        let mut parts = token.split('.');
        let version = parts.next().unwrap_or("");
        let key_id = parts.next().unwrap_or("");
        let body = parts.next().unwrap_or("");
        if version != VERSION || key_id.is_empty() || body.is_empty() || parts.next().is_some() {
            return Err("the endpoint token is malformed".to_string());
        }
        let key = self
            .keys
            .iter()
            .find(|key| key.id == key_id)
            .ok_or_else(|| "the endpoint key id is not configured".to_string())?;
        let bytes = URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| "the endpoint token is not base64url".to_string())?;
        if bytes.len() <= NONCE_BYTES + 16 {
            return Err("the endpoint token is too short".to_string());
        }
        let (nonce, ciphertext) = bytes.split_at(NONCE_BYTES);
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&key.key));
        let aad = format!("{AAD_PREFIX}{key_id}");
        let plaintext = cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "the endpoint token could not be opened".to_string())?;
        let claims: RoutingClaims = serde_json::from_slice(&plaintext)
            .map_err(|_| "the endpoint routing claims are malformed".to_string())?;
        claims.validate()?;
        Ok(claims)
    }
}
