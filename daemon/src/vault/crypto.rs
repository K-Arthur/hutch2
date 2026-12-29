//! Authenticated encryption for Vault records.
//!
//! Every record gets a random data key. The secret is sealed under that data
//! key with XChaCha20-Poly1305; the data key is wrapped under a key-encryption
//! key derived from the master key with HKDF-SHA256. The wrapped key and the
//! ciphertext each carry AAD bound to the record identity and ownership.

use std::fmt::Write as _;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::json::Json;

use super::error::VaultError;

pub const ENVELOPE_VERSION: u32 = 1;
const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 24;
const KEK_SALT: &[u8] = b"hutch-vault-kek-salt-v1";
const AUDIT_SALT: &[u8] = b"hutch-vault-audit-salt-v1";

type HmacSha256 = Hmac<Sha256>;

/// A generated data key; wiped on drop as a best-effort memory hygiene measure.
pub struct DataKey([u8; KEY_BYTES]);

impl DataKey {
    fn generate() -> Result<Self, VaultError> {
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|_| random_error())?;
        Ok(Self(bytes))
    }

    fn from_bytes(bytes: [u8; KEY_BYTES]) -> Self {
        Self(bytes)
    }

    fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }
}

impl Drop for DataKey {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// The versioned encryption envelope stored for one Vault record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub version: u32,
    pub key_id: String,
    pub wrap_nonce: String,
    pub wrapped_dek: String,
    pub value_nonce: String,
    pub ciphertext: String,
}

impl Envelope {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("version", Json::from(self.version)),
            ("key_id", Json::string(&self.key_id)),
            ("wrap_nonce", Json::string(&self.wrap_nonce)),
            ("wrapped_dek", Json::string(&self.wrapped_dek)),
            ("value_nonce", Json::string(&self.value_nonce)),
            ("ciphertext", Json::string(&self.ciphertext)),
        ])
    }

    pub fn from_json(value: &Json) -> Result<Self, VaultError> {
        let text = |name: &str| {
            value
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| VaultError::Invalid("the vault envelope is malformed".to_string()))
        };
        let version = value.get("version").and_then(Json::as_u32).ok_or_else(|| {
            VaultError::Invalid("the vault envelope version is missing".to_string())
        })?;
        Ok(Self {
            version,
            key_id: text("key_id")?,
            wrap_nonce: text("wrap_nonce")?,
            wrapped_dek: text("wrapped_dek")?,
            value_nonce: text("value_nonce")?,
            ciphertext: text("ciphertext")?,
        })
    }
}

/// Build the AAD bound to a record's identity, ownership, kind and value
/// revision. Metadata such as the display label is deliberately excluded so a
/// label change does not require re-encryption; identity and ownership are not.
pub fn binding(record_id: &str, owner: &str, kind: &str, revision: u64) -> String {
    format!("{record_id}|{owner}|{kind}|{revision}")
}

pub fn derive_kek(master: &[u8; KEY_BYTES], key_id: &str) -> Result<[u8; KEY_BYTES], VaultError> {
    let hkdf = Hkdf::<Sha256>::new(Some(KEK_SALT), master);
    let mut out = [0u8; KEY_BYTES];
    hkdf.expand(format!("hutch-vault-kek-v1:{key_id}").as_bytes(), &mut out)
        .map_err(|_| {
            VaultError::KeyUnavailable("cannot derive the vault encryption key".to_string())
        })?;
    Ok(out)
}

pub fn derive_audit_key(master: &[u8; KEY_BYTES]) -> Result<[u8; KEY_BYTES], VaultError> {
    let hkdf = Hkdf::<Sha256>::new(Some(AUDIT_SALT), master);
    let mut out = [0u8; KEY_BYTES];
    hkdf.expand(b"hutch-vault-audit-v1", &mut out)
        .map_err(|_| VaultError::KeyUnavailable("cannot derive the vault audit key".to_string()))?;
    Ok(out)
}

pub fn hmac_sha256(key: &[u8; KEY_BYTES], data: &[u8]) -> Result<[u8; KEY_BYTES], VaultError> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key)
        .map_err(|_| VaultError::Invalid("cannot initialise the vault audit MAC".to_string()))?;
    mac.update(data);
    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; KEY_BYTES];
    out.copy_from_slice(&bytes);
    Ok(out)
}

pub fn hmac_verify(key: &[u8; KEY_BYTES], data: &[u8], expected_hex: &str) -> bool {
    let Ok(expected) = decode_hex(expected_hex) else {
        return false;
    };
    let Ok(mut mac) = <HmacSha256 as Mac>::new_from_slice(key) else {
        return false;
    };
    mac.update(data);
    mac.verify_slice(&expected).is_ok()
}

/// Seal a secret under a fresh data key wrapped by the master key.
pub fn seal(
    master: &[u8; KEY_BYTES],
    key_id: &str,
    binding_value: &str,
    secret: &[u8],
) -> Result<Envelope, VaultError> {
    if secret.is_empty() {
        return Err(VaultError::Invalid(
            "refusing to store an empty secret".to_string(),
        ));
    }
    let dek = DataKey::generate()?;
    let wrap_key = derive_kek(master, key_id)?;
    let wrap_nonce = random_nonce()?;
    let value_nonce = random_nonce()?;
    let wrap_aad = wrap_aad(key_id, binding_value);
    let value_aad = value_aad(binding_value);
    let wrapped = cipher(&wrap_key)?
        .encrypt(
            XNonce::from_slice(&wrap_nonce),
            Payload {
                msg: dek.bytes(),
                aad: wrap_aad.as_bytes(),
            },
        )
        .map_err(|_| {
            VaultError::CorruptCiphertext("the data key could not be wrapped".to_string())
        })?;
    let ciphertext = cipher(dek.bytes())?
        .encrypt(
            XNonce::from_slice(&value_nonce),
            Payload {
                msg: secret,
                aad: value_aad.as_bytes(),
            },
        )
        .map_err(|_| {
            VaultError::CorruptCiphertext("the secret could not be encrypted".to_string())
        })?;
    Ok(Envelope {
        version: ENVELOPE_VERSION,
        key_id: key_id.to_string(),
        wrap_nonce: encode_hex(&wrap_nonce),
        wrapped_dek: encode_hex(&wrapped),
        value_nonce: encode_hex(&value_nonce),
        ciphertext: encode_hex(&ciphertext),
    })
}

/// Open a record envelope with the master key named by its `key_id`.
pub fn open(
    master: &[u8; KEY_BYTES],
    key_id: &str,
    envelope: &Envelope,
    binding_value: &str,
) -> Result<Vec<u8>, VaultError> {
    if envelope.version != ENVELOPE_VERSION {
        return Err(VaultError::Unsupported(format!(
            "vault envelope version {} is not supported",
            envelope.version
        )));
    }
    if envelope.key_id != key_id {
        return Err(VaultError::KeyUnavailable(format!(
            "record is sealed with key {} which is not the active key",
            envelope.key_id
        )));
    }
    let dek = unwrap_dek(master, key_id, envelope, binding_value)?;
    let nonce = nonce(&envelope.value_nonce)?;
    let ciphertext = decode_hex(&envelope.ciphertext).map_err(|_| {
        VaultError::CorruptCiphertext("the vault ciphertext is malformed".to_string())
    })?;
    cipher(dek.bytes())?
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: value_aad(binding_value).as_bytes(),
            },
        )
        .map_err(|_| {
            VaultError::CorruptCiphertext(
                "the vault ciphertext failed authentication or was moved between records"
                    .to_string(),
            )
        })
}

/// Rewrap a record's data key under a new master key without touching the
/// secret ciphertext.
pub fn rewrap(
    old_master: &[u8; KEY_BYTES],
    new_master: &[u8; KEY_BYTES],
    new_key_id: &str,
    envelope: &Envelope,
    binding_value: &str,
) -> Result<Envelope, VaultError> {
    let dek = unwrap_dek(old_master, &envelope.key_id, envelope, binding_value)?;
    let wrap_key = derive_kek(new_master, new_key_id)?;
    let wrap_nonce = random_nonce()?;
    let wrapped = cipher(&wrap_key)?
        .encrypt(
            XNonce::from_slice(&wrap_nonce),
            Payload {
                msg: dek.bytes(),
                aad: wrap_aad(new_key_id, binding_value).as_bytes(),
            },
        )
        .map_err(|_| {
            VaultError::CorruptCiphertext("the data key could not be rewrapped".to_string())
        })?;
    Ok(Envelope {
        version: ENVELOPE_VERSION,
        key_id: new_key_id.to_string(),
        wrap_nonce: encode_hex(&wrap_nonce),
        wrapped_dek: encode_hex(&wrapped),
        value_nonce: envelope.value_nonce.clone(),
        ciphertext: envelope.ciphertext.clone(),
    })
}

fn unwrap_dek(
    master: &[u8; KEY_BYTES],
    key_id: &str,
    envelope: &Envelope,
    binding_value: &str,
) -> Result<DataKey, VaultError> {
    let wrap_key = derive_kek(master, key_id)?;
    let nonce = nonce(&envelope.wrap_nonce)?;
    let wrapped = decode_hex(&envelope.wrapped_dek).map_err(|_| {
        VaultError::CorruptCiphertext("the wrapped data key is malformed".to_string())
    })?;
    let raw = cipher(&wrap_key)?
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &wrapped,
                aad: wrap_aad(key_id, binding_value).as_bytes(),
            },
        )
        .map_err(|_| {
            VaultError::CorruptCiphertext(
                "the wrapped data key failed authentication or was moved between records"
                    .to_string(),
            )
        })?;
    let bytes: [u8; KEY_BYTES] = raw.try_into().map_err(|_| {
        VaultError::CorruptCiphertext("the wrapped data key is malformed".to_string())
    })?;
    Ok(DataKey::from_bytes(bytes))
}

fn cipher(key: &[u8; KEY_BYTES]) -> Result<XChaCha20Poly1305, VaultError> {
    XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| VaultError::KeyUnavailable("the vault key is invalid".to_string()))
}

fn wrap_aad(key_id: &str, binding_value: &str) -> String {
    format!("hutch-vault-dek-v1|{key_id}|{binding_value}")
}

fn value_aad(binding_value: &str) -> String {
    format!("hutch-vault-value-v1|{binding_value}")
}

fn random_nonce() -> Result<[u8; NONCE_BYTES], VaultError> {
    let mut bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| random_error())?;
    Ok(bytes)
}

fn nonce(hex: &str) -> Result<[u8; NONCE_BYTES], VaultError> {
    let bytes = decode_hex(hex)
        .map_err(|_| VaultError::CorruptCiphertext("the vault nonce is malformed".to_string()))?;
    bytes
        .try_into()
        .map_err(|_| VaultError::CorruptCiphertext("the vault nonce is malformed".to_string()))
}

fn random_error() -> VaultError {
    VaultError::KeyUnavailable("the system random source is unavailable".to_string())
}

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn decode_hex(text: &str) -> Result<Vec<u8>, VaultError> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return Err(VaultError::Invalid(
            "the hex value is malformed".to_string(),
        ));
    }
    (0..text.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&text[index..index + 2], 16)
                .map_err(|_| VaultError::Invalid("the hex value is malformed".to_string()))
        })
        .collect()
}

pub fn parse_key_hex(text: &str) -> Result<[u8; KEY_BYTES], VaultError> {
    let trimmed = text.trim();
    let bytes = decode_hex(trimmed).map_err(|_| {
        VaultError::KeyUnavailable(
            "the vault master key must be 64 hexadecimal characters".to_string(),
        )
    })?;
    bytes.try_into().map_err(|_| {
        VaultError::KeyUnavailable(
            "the vault master key must be 64 hexadecimal characters".to_string(),
        )
    })
}
