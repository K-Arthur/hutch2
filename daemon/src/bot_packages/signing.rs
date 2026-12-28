//! The user's bot package publisher key and Ed25519 signatures.
//!
//! The private key lives only in the OS keychain slot
//! `keychain:<service>/publisher` through the secret allowlist; it is made on
//! the first export and never written to a file, a log or a package. A
//! package carries the public key and a signature over its canonical bytes.

use ed25519_dalek::{Signer, SigningKey};

use crate::json::Json;
use crate::provider::CredentialStore;

use super::canonical::canonical;

fn reference() -> String {
    format!(
        "keychain:{}/publisher",
        crate::setup::catalog::keychain_service()
    )
}

/// The publisher key, made and stored the first time it is needed.
pub fn publisher_key(credentials: &dyn CredentialStore) -> Result<SigningKey, String> {
    let slot = reference();
    if credentials.publisher_key_present(&slot)? {
        let text = credentials.publisher_key_resolve(&slot)?;
        return key_from_hex(&text);
    }
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    let key = SigningKey::from_bytes(&seed);
    credentials.publisher_key_store(&slot, &hex(&seed))?;
    Ok(key)
}

/// The public half of the user's publisher key, if one exists yet.
pub fn own_public_key(credentials: &dyn CredentialStore) -> Result<Option<String>, String> {
    let slot = reference();
    if !credentials.publisher_key_present(&slot)? {
        return Ok(None);
    }
    let key = key_from_hex(&credentials.publisher_key_resolve(&slot)?)?;
    Ok(Some(public_hex(&key)))
}

pub fn public_hex(key: &SigningKey) -> String {
    hex(key.verifying_key().as_bytes())
}

/// Signs the package's canonical bytes.
pub fn sign(key: &SigningKey, package: &Json) -> String {
    hex(&key.sign(canonical(package).as_bytes()).to_bytes())
}

/// Checks the package's signature against the key its manifest names.
pub fn verify(package: &Json, publisher_key: &str) -> Result<(), String> {
    let signature = package
        .get("signature")
        .and_then(Json::as_str)
        .ok_or_else(|| "the package has no signature".to_string())?;
    crate::push::verify_signature(publisher_key, canonical(package).as_bytes(), signature)
        .map_err(|_| "the package signature does not match its publisher key".to_string())
}

/// A short form of a public key people can compare by eye.
pub fn fingerprint(public_key: &str) -> String {
    let digest = crate::sha256::sha256_hex(public_key.as_bytes());
    digest
        .as_bytes()
        .chunks(4)
        .take(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

fn key_from_hex(text: &str) -> Result<SigningKey, String> {
    let bytes = decode(text.trim())?;
    let seed: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "the stored publisher key has the wrong length".to_string())?;
    Ok(SigningKey::from_bytes(&seed))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("the stored publisher key is not hex".to_string());
    }
    (0..text.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&text[index..index + 2], 16)
                .map_err(|_| "the stored publisher key is not hex".to_string())
        })
        .collect()
}
