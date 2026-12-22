//! XChaCha20-Poly1305 encryption for the end-to-end encrypted sync bundle.
//! The sync key never leaves the linked computers.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 24;

pub fn generate_key_hex() -> Result<String, String> {
    let mut key = [0u8; KEY_BYTES];
    getrandom::fill(&mut key).map_err(|_| "the system random source is unavailable".to_string())?;
    Ok(encode_hex(&key))
}

pub fn normalize_key(value: &str) -> Result<[u8; KEY_BYTES], String> {
    let bytes =
        decode_hex(value).map_err(|_| "the sync key must be 64 hex characters".to_string())?;
    bytes
        .try_into()
        .map_err(|_| "the sync key must be 64 hex characters".to_string())
}

pub fn encrypt(key_hex: &str, plaintext: &[u8]) -> Result<String, String> {
    let key = normalize_key(key_hex)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "the sync key is invalid".to_string())?;
    let mut nonce_bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| "the sync bundle could not be encrypted".to_string())?;
    let mut blob = nonce_bytes.to_vec();
    blob.extend_from_slice(&ciphertext);
    Ok(encode_hex(&blob))
}

pub fn decrypt(key_hex: &str, blob_hex: &str) -> Result<Vec<u8>, String> {
    let key = normalize_key(key_hex)?;
    let blob = decode_hex(blob_hex).map_err(|_| "the sync bundle is not valid hex".to_string())?;
    if blob.len() <= NONCE_BYTES {
        return Err("the sync bundle is malformed".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "the sync key is invalid".to_string())?;
    let (nonce, ciphertext) = blob.split_at(NONCE_BYTES);
    cipher
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| "the sync bundle could not be decrypted".to_string())
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return Err("the hex value is malformed".to_string());
    }
    (0..text.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&text[index..index + 2], 16)
                .map_err(|_| "the hex value is malformed".to_string())
        })
        .collect()
}
