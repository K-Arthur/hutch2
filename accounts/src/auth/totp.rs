//! RFC 6238 TOTP over HMAC-SHA1 with RFC 4226 dynamic truncation.
//!
//! Thirty-second steps, six digits, one step of clock skew either side, and a
//! monotonic last-used step so a code cannot be replayed. The HMAC and SHA-1
//! primitives come from vetted crates; only the standards-defined bit packing
//! lives here.

use hmac::{Hmac, Mac};
use sha1::Sha1;

use super::encoding::{base32_decode, base32_encode, constant_time_eq, percent_encode};
use crate::error::ApiError;

pub const PERIOD_SECONDS: u64 = 30;
pub const DIGITS: u32 = 6;
pub const SKEW_STEPS: u64 = 1;
const SECRET_BYTES: usize = 20;
const ISSUER: &str = "Hutch";

/// Generate a fresh 160-bit TOTP secret encoded as unpadded base32.
pub fn generate_secret() -> Result<String, ApiError> {
    let mut bytes = [0u8; SECRET_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|_| ApiError::internal("the system random source is unavailable"))?;
    Ok(base32_encode(&bytes))
}

/// Compute the six-digit code for a fixed time step.
pub fn code_for_step(secret: &str, step: u64) -> Option<String> {
    let key = base32_decode(secret)?;
    if key.is_empty() {
        return None;
    }
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    if offset + 4 > digest.len() {
        return None;
    }
    let binary = (u32::from(digest[offset] & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    let modulus = 10u32.pow(DIGITS);
    Some(format!(
        "{:0width$}",
        binary % modulus,
        width = DIGITS as usize
    ))
}

/// Verify a code against the current step plus or minus one step of clock
/// skew. Returns the matched step when it is newer than `last_used_step`.
pub fn verify(secret: &str, code: &str, now: u64, last_used_step: Option<u64>) -> Option<u64> {
    let code = code.trim();
    if code.len() != DIGITS as usize || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let current = now / PERIOD_SECONDS;
    let mut matched = None;
    for step in current.saturating_sub(SKEW_STEPS)..=current.saturating_add(SKEW_STEPS) {
        if last_used_step.is_some_and(|last| step <= last) {
            continue;
        }
        let expected = code_for_step(secret, step)?;
        if constant_time_eq(expected.as_bytes(), code.as_bytes()) {
            matched = Some(step);
        }
    }
    matched
}

/// Build the `otpauth://totp/...` provisioning URI shown once at enrollment.
pub fn otpauth_uri(account_label: &str, secret: &str) -> String {
    let label = percent_encode(&format!("{ISSUER}:{account_label}"));
    format!(
        "otpauth://totp/{label}?secret={secret}&issuer={ISSUER}&algorithm=SHA1&digits={DIGITS}&period={PERIOD_SECONDS}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_sha1_test_vector_matches() {
        // RFC 6238 appendix B, SHA-1 secret "12345678901234567890", T=59s
        // gives 94287082; six-digit truncation is 287082.
        let secret = base32_encode(b"12345678901234567890");
        assert_eq!(code_for_step(&secret, 59 / 30).as_deref(), Some("287082"));
    }

    #[test]
    fn rfc4226_hotp_vectors_match_for_small_steps() {
        let secret = base32_encode(b"12345678901234567890");
        assert_eq!(code_for_step(&secret, 0).as_deref(), Some("755224"));
        assert_eq!(code_for_step(&secret, 1).as_deref(), Some("287082"));
        assert_eq!(code_for_step(&secret, 2).as_deref(), Some("359152"));
    }

    #[test]
    fn verify_accepts_skew_and_blocks_replay() {
        let secret = generate_secret().expect("secret");
        let now = 1_800_000_000;
        let current = now / PERIOD_SECONDS;
        let previous = code_for_step(&secret, current - 1).expect("previous");
        assert_eq!(verify(&secret, &previous, now, None), Some(current - 1));
        let current_code = code_for_step(&secret, current).expect("current");
        assert_eq!(verify(&secret, &current_code, now, None), Some(current));
        assert_eq!(verify(&secret, &current_code, now, Some(current)), None);
        assert_eq!(verify(&secret, "abcdef", now, None), None);
        let far = code_for_step(&secret, current + 2).expect("future");
        assert_eq!(verify(&secret, &far, now, None), None);
    }
}
