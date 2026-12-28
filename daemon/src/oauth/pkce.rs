//! PKCE (RFC 7636) with the S256 method only; `plain` is never offered.

use crate::sha256::digest_bytes;
use crate::subscription::encoding::{base64url, random_token};

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// A fresh verifier (32 random bytes, 43 base64url characters) and its
/// S256 challenge.
pub fn generate() -> Result<Pkce, String> {
    let verifier = random_token(32)?;
    let challenge = challenge(&verifier);
    Ok(Pkce {
        verifier,
        challenge,
    })
}

pub fn challenge(verifier: &str) -> String {
    base64url(&digest_bytes(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_rfc_7636_appendix_b_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifiers_are_fresh_and_long_enough() {
        let first = generate().unwrap();
        let second = generate().unwrap();
        assert_ne!(first.verifier, second.verifier);
        assert!((43..=128).contains(&first.verifier.len()));
    }
}
