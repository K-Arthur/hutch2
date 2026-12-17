//! Ed25519 verification for phone-signed approval decisions.
//!
//! The phone holds the private key; the daemon only stores and reads the
//! public key from the live device registry. The canonical message binds the
//! approval id, decision, device id, timestamp and nonce so a signature cannot
//! be reused for another approval, decision or moment.

use ed25519_dalek::{Signature, VerifyingKey};

use super::hex;

/// Clock skew allowed on a signed decision timestamp.
pub const MAX_SKEW_MS: i128 = 60_000;
const PUBLIC_KEY_BYTES: usize = 32;
const SIGNATURE_BYTES: usize = 64;

/// Build the exact bytes a phone signs for one approval decision.
pub fn canonical_approval_message(
    approval_id: &str,
    decision: &str,
    device_id: &str,
    timestamp: &str,
    nonce: &str,
) -> String {
    format!("hutch-approval-v1\n{approval_id}\n{decision}\n{device_id}\n{timestamp}\n{nonce}")
}

/// Verify one hex-encoded Ed25519 signature over `message` with the stored
/// hex-encoded public key. Any malformed input is a verification failure.
pub fn verify_signature(
    public_key_hex: &str,
    message: &[u8],
    signature_hex: &str,
) -> Result<(), String> {
    let key_bytes = hex::decode(public_key_hex)?;
    let key_array: [u8; PUBLIC_KEY_BYTES] = key_bytes
        .try_into()
        .map_err(|_| "the device public key has the wrong length".to_string())?;
    let verifying = VerifyingKey::from_bytes(&key_array)
        .map_err(|_| "the device public key is invalid".to_string())?;
    let signature_bytes = hex::decode(signature_hex)?;
    let signature_array: [u8; SIGNATURE_BYTES] = signature_bytes
        .try_into()
        .map_err(|_| "the signature has the wrong length".to_string())?;
    let signature = Signature::from_bytes(&signature_array);
    verifying
        .verify_strict(message, &signature)
        .map_err(|_| "the signature does not match the device key and decision".to_string())
}

/// Validate a signed timestamp against the daemon clock in milliseconds.
pub fn check_timestamp(timestamp: &str, now_ms: i128) -> Result<(), String> {
    let parsed = timestamp
        .trim()
        .parse::<i128>()
        .map_err(|_| "the signed timestamp is not a number".to_string())?;
    if parsed <= 0 || (now_ms - parsed).abs() > MAX_SKEW_MS {
        return Err("the signed timestamp is outside the accepted window".to_string());
    }
    Ok(())
}

/// Validate the nonce shape before it enters the replay cache.
pub fn validate_nonce(nonce: &str) -> Result<(), String> {
    if !(16..=128).contains(&nonce.len()) {
        return Err("the decision nonce has the wrong length".to_string());
    }
    if !nonce
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err("the decision nonce contains invalid characters".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn canonical_message_matches_the_documented_format() {
        let text = canonical_approval_message(
            "hutch-approval-1",
            "approve_once",
            "dev-abc",
            "1797485542839",
            "nonce-0123456789abcdef",
        );
        assert_eq!(
            text,
            "hutch-approval-v1\nhutch-approval-1\napprove_once\ndev-abc\n1797485542839\nnonce-0123456789abcdef"
        );
    }

    #[test]
    fn verifies_a_real_signature_and_refuses_tampering() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let public = hex::encode(signing.verifying_key().as_bytes());
        let message = canonical_approval_message("a", "deny", "d", "1", "nonce-0123456789abcdef");
        let signature = hex::encode(&signing.sign(message.as_bytes()).to_bytes());
        assert!(verify_signature(&public, message.as_bytes(), &signature).is_ok());
        let tampered = canonical_approval_message("b", "deny", "d", "1", "nonce-0123456789abcdef");
        assert!(verify_signature(&public, tampered.as_bytes(), &signature).is_err());
        let other = SigningKey::from_bytes(&[8u8; 32]);
        let other_public = hex::encode(other.verifying_key().as_bytes());
        assert!(verify_signature(&other_public, message.as_bytes(), &signature).is_err());
        assert!(verify_signature("not-hex", message.as_bytes(), &signature).is_err());
    }

    #[test]
    fn timestamp_and_nonce_edges_are_strict() {
        assert!(check_timestamp("1000000", 1_000_000).is_ok());
        assert!(check_timestamp("1000000", 1_060_000).is_ok());
        assert!(check_timestamp("1000000", 1_060_001).is_err());
        assert!(check_timestamp("0", 1).is_err());
        assert!(check_timestamp("abc", 1).is_err());
        assert!(validate_nonce("0123456789abcdef").is_ok());
        assert!(validate_nonce("short").is_err());
        assert!(validate_nonce("0123456789abcdef\n").is_err());
    }
}
