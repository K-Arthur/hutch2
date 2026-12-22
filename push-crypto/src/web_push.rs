//! RFC 8291 Web Push encryption: one aes128gcm record, P-256 ECDH, HKDF-SHA256.
//!
//! The record header is salt(16) || rs(4) || idlen(1) || keyid(65), followed by
//! AES-128-GCM ciphertext with its 16-byte tag. `keyid` is the ephemeral
//! application-server public key; the padding delimiter is 0x02.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use hkdf::Hkdf;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

const SALT_LEN: usize = 16;
const KEY_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const PUBLIC_KEY_LEN: usize = 65;
const KEY_INFO_PREFIX: &[u8] = b"WebPush: info\0";
const CEK_INFO: &[u8] = b"Content-Encoding: aes128gcm\0";
const NONCE_INFO: &[u8] = b"Content-Encoding: nonce\0";

/// The aes128gcm record size field (RFC 8291 recommends 4096).
pub const RECORD_SIZE: u32 = 4096;
/// Header length: salt 16 + rs 4 + idlen 1 + keyid 65.
pub const HEADER_LEN: usize = SALT_LEN + 4 + 1 + PUBLIC_KEY_LEN;

/// Encrypt one padded plaintext to a device P-256 public key with OS entropy.
pub fn encrypt(
    device_public: &[u8],
    auth_secret: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; SALT_LEN];
    let mut ephemeral = [0u8; 32];
    getrandom::fill(&mut salt)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    getrandom::fill(&mut ephemeral)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    encrypt_with(device_public, auth_secret, plaintext, salt, &ephemeral)
}

/// Deterministic encryption entry point used by tests and vector checks.
pub fn encrypt_with(
    device_public: &[u8],
    auth_secret: &[u8; 16],
    plaintext: &[u8],
    salt: [u8; SALT_LEN],
    ephemeral_secret: &[u8; 32],
) -> Result<Vec<u8>, String> {
    let device = parse_public(device_public)?;
    let ephemeral = SecretKey::from_slice(ephemeral_secret)
        .map_err(|_| "the ephemeral P-256 key is invalid".to_string())?;
    let as_public = public_bytes(&ephemeral.public_key())?;
    let shared = shared_secret(&ephemeral, &device);
    let (cek, nonce) = derive_keys(auth_secret, &salt, &shared, device_public, &as_public)?;
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| "invalid AES key".to_string())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext)
        .map_err(|_| "cannot encrypt the push payload".to_string())?;
    Ok(assemble_record(&salt, &as_public, &ciphertext))
}

/// Decrypt one aes128gcm record with the device P-256 private scalar.
pub fn decrypt(
    device_private: &[u8; 32],
    auth_secret: &[u8; 16],
    record: &[u8],
) -> Result<Vec<u8>, String> {
    let parsed = parse_record(record)?;
    let device = SecretKey::from_slice(device_private)
        .map_err(|_| "the device P-256 private key is invalid".to_string())?;
    let as_public = parse_public(parsed.keyid)?;
    let shared = shared_secret(&device, &as_public);
    let device_public = public_bytes(&device.public_key())?;
    let (cek, nonce) = derive_keys(
        auth_secret,
        parsed.salt,
        &shared,
        &device_public,
        parsed.keyid,
    )?;
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| "invalid AES key".to_string())?;
    cipher
        .decrypt(Nonce::from_slice(&nonce), parsed.ciphertext)
        .map_err(|_| "the push payload could not be decrypted".to_string())
}

struct ParsedRecord<'a> {
    salt: &'a [u8; SALT_LEN],
    keyid: &'a [u8],
    ciphertext: &'a [u8],
}

fn parse_record(record: &[u8]) -> Result<ParsedRecord<'_>, String> {
    if record.len() <= HEADER_LEN + TAG_LEN {
        return Err("the push record is too short".to_string());
    }
    let salt = record[..SALT_LEN]
        .try_into()
        .map_err(|_| "the push record salt is invalid".to_string())?;
    let rs = u32::from_be_bytes(
        record[SALT_LEN..SALT_LEN + 4]
            .try_into()
            .map_err(|_| "the push record size is invalid".to_string())?,
    );
    if rs != RECORD_SIZE {
        return Err("the push record size is not supported".to_string());
    }
    let idlen = record[SALT_LEN + 4] as usize;
    if idlen != PUBLIC_KEY_LEN {
        return Err("the push record key id length is invalid".to_string());
    }
    let key_start = SALT_LEN + 5;
    let key_end = key_start + idlen;
    if record.len() <= key_end + TAG_LEN {
        return Err("the push record ciphertext is too short".to_string());
    }
    Ok(ParsedRecord {
        salt,
        keyid: &record[key_start..key_end],
        ciphertext: &record[key_end..],
    })
}

fn assemble_record(salt: &[u8; SALT_LEN], as_public: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    out.push(PUBLIC_KEY_LEN as u8);
    out.extend_from_slice(as_public);
    out.extend_from_slice(ciphertext);
    out
}

fn parse_public(bytes: &[u8]) -> Result<PublicKey, String> {
    if bytes.len() != PUBLIC_KEY_LEN || bytes[0] != 0x04 {
        return Err("the device public key must be an uncompressed P-256 point".to_string());
    }
    PublicKey::from_sec1_bytes(bytes)
        .map_err(|_| "the device public key is not on P-256".to_string())
}

fn public_bytes(key: &PublicKey) -> Result<Vec<u8>, String> {
    let point = key.to_encoded_point(false);
    let bytes = point.as_bytes();
    if bytes.len() != PUBLIC_KEY_LEN {
        return Err("the P-256 public key is not uncompressed".to_string());
    }
    Ok(bytes.to_vec())
}

fn shared_secret(secret: &SecretKey, peer: &PublicKey) -> Vec<u8> {
    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
    shared.raw_secret_bytes().to_vec()
}

fn derive_keys(
    auth_secret: &[u8; 16],
    salt: &[u8; SALT_LEN],
    shared: &[u8],
    device_public: &[u8],
    as_public: &[u8],
) -> Result<([u8; KEY_LEN], [u8; NONCE_LEN]), String> {
    let mut info = Vec::with_capacity(KEY_INFO_PREFIX.len() + 130);
    info.extend_from_slice(KEY_INFO_PREFIX);
    info.extend_from_slice(device_public);
    info.extend_from_slice(as_public);
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth_secret), shared)
        .expand(&info, &mut ikm)
        .map_err(|_| "HKDF key derivation failed".to_string())?;
    let hkdf = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; KEY_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    hkdf.expand(CEK_INFO, &mut cek)
        .map_err(|_| "HKDF CEK derivation failed".to_string())?;
    hkdf.expand(NONCE_INFO, &mut nonce)
        .map_err(|_| "HKDF nonce derivation failed".to_string())?;
    Ok((cek, nonce))
}

/// Encode bytes as unpadded base64url (used by the mobile bridge and tests).
pub fn base64url(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode strict unpadded base64url.
pub fn decode_base64url(text: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| "the value is not base64url".to_string())
}

/// Generate a fresh device P-256 key pair: private scalar and SEC1 public key.
pub fn generate_device_keypair() -> Result<([u8; 32], Vec<u8>), String> {
    let mut scalar = [0u8; 32];
    getrandom::fill(&mut scalar)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    let secret = SecretKey::from_slice(&scalar)
        .map_err(|_| "the generated P-256 key is invalid".to_string())?;
    let public = public_bytes(&secret.public_key())?;
    let bytes: [u8; 32] = secret.to_bytes().into();
    Ok((bytes, public))
}

/// Validate an uncompressed P-256 public key before storing or encrypting.
pub fn validate_device_public_key(bytes: &[u8]) -> bool {
    parse_public(bytes).is_ok()
}
