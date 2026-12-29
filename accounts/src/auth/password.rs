//! Password hashing with Argon2id and secure PHC encoding.
//!
//! Parameters follow OWASP's minimum Argon2id profile (19 MiB memory, 2
//! iterations, 1 lane, 32-byte output). Passwords are bounded to 12-256 bytes,
//! hashed with a random 16-byte salt and verified through the PHC string so a
//! future parameter increase can verify old hashes and rehash on sign-in.

use std::sync::OnceLock;

use argon2::password_hash::SaltString;
use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};

use crate::error::ApiError;

pub const MIN_PASSWORD_BYTES: usize = 12;
pub const MAX_PASSWORD_BYTES: usize = 256;
const MEMORY_KIB: u32 = 19_456;
const ITERATIONS: u32 = 2;
const LANES: u32 = 1;
const OUTPUT_BYTES: usize = 32;
const SALT_BYTES: usize = 16;

pub fn validate_password(password: &str) -> Result<(), ApiError> {
    let length = password.len();
    if length < MIN_PASSWORD_BYTES {
        return Err(ApiError::bad_request(
            "the password must be at least 12 characters",
        ));
    }
    if length > MAX_PASSWORD_BYTES {
        return Err(ApiError::bad_request("the password is too long"));
    }
    if password.chars().any(char::is_control) || password.trim().is_empty() {
        return Err(ApiError::bad_request(
            "the password contains unsupported characters",
        ));
    }
    Ok(())
}

pub fn hash_password(password: &str) -> Result<String, ApiError> {
    validate_password(password)?;
    let mut salt = [0u8; SALT_BYTES];
    getrandom::fill(&mut salt)
        .map_err(|_| ApiError::internal("the system random source is unavailable"))?;
    let salt = SaltString::encode_b64(&salt)
        .map_err(|_| ApiError::internal("the password salt could not be encoded"))?;
    let hash = argon()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|_| ApiError::internal("the password could not be hashed"))?;
    Ok(hash.to_string())
}

pub fn verify_password(phc: &str, password: &str) -> bool {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(phc) else {
        return false;
    };
    argon()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Burn an equivalent Argon2id verification for unknown emails so sign-in
/// timing does not distinguish registered addresses from new ones.
pub fn dummy_verify(password: &str) {
    let phc = dummy_hash();
    let _ = verify_password(phc, password);
}

fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        let mut salt = [0u8; SALT_BYTES];
        let _ = getrandom::fill(&mut salt);
        let salt = SaltString::encode_b64(&salt)
            .unwrap_or_else(|_| unreachable!("sixteen bytes always encode as a salt"));
        argon()
            .hash_password(b"hutch-dummy-timing-password", &salt)
            .map(|hash| hash.to_string())
            .unwrap_or_else(|_| {
                "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzYWx0$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                    .to_string()
            })
    })
}

fn argon() -> Argon2<'static> {
    let params = Params::new(MEMORY_KIB, ITERATIONS, LANES, Some(OUTPUT_BYTES))
        .expect("static Argon2id parameters are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}
