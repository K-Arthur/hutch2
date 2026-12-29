//! State transitions for TOTP MFA enrollment, verification, single-use
//! recovery codes and short-lived sign-in challenges. All mutations run inside
//! the store transaction so a code or recovery token can be consumed only
//! once even under concurrent requests.

use crate::auth::encoding::{base32_encode, constant_time_eq};
use crate::auth::model::{AuthStore, MfaChallenge, MfaRecord, RecoveryCode};
use crate::auth::totp;
use crate::error::ApiError;
use crate::store::{random_token, sha256_hex};

pub const RECOVERY_CODE_COUNT: usize = 10;
pub const CHALLENGE_TTL_SECONDS: u64 = 300;
pub const MAX_CHALLENGE_ATTEMPTS: u32 = 5;
const RECOVERY_CODE_BYTES: usize = 10;
const RECOVERY_CODE_CHARS: usize = 16;
const ENROLLMENT_TTL_SECONDS: u64 = 15 * 60;
const MAX_CHALLENGES_PER_ACCOUNT: usize = 5;

pub fn begin_enrollment(
    auth: &mut AuthStore,
    account_id: &str,
    now: u64,
) -> Result<String, ApiError> {
    if auth
        .mfa
        .get(account_id)
        .is_some_and(|record| record.confirmed)
    {
        return Err(ApiError::conflict(
            "mfa_already_enabled",
            "two-step verification is already enabled for this account",
        ));
    }
    let secret = totp::generate_secret()?;
    auth.mfa.insert(
        account_id.to_string(),
        MfaRecord {
            secret: secret.clone(),
            confirmed: false,
            created_at: now,
            confirmed_at: None,
            last_used_step: None,
            recovery_codes: Vec::new(),
            recovery_generated_at: None,
        },
    );
    Ok(secret)
}

pub fn confirm_enrollment(
    auth: &mut AuthStore,
    account_id: &str,
    code: &str,
    now: u64,
) -> Result<Vec<String>, ApiError> {
    let Some(record) = auth.mfa.get_mut(account_id) else {
        return Err(ApiError::bad_request(
            "start two-step verification enrollment before confirming it",
        ));
    };
    if record.confirmed {
        return Err(ApiError::conflict(
            "mfa_already_enabled",
            "two-step verification is already enabled for this account",
        ));
    }
    if now.saturating_sub(record.created_at) > ENROLLMENT_TTL_SECONDS {
        auth.mfa.remove(account_id);
        return Err(ApiError::bad_request(
            "the enrollment expired; start again to get a new key",
        ));
    }
    let Some(step) = totp::verify(&record.secret, code, now, record.last_used_step) else {
        return Err(code_error());
    };
    record.last_used_step = Some(step);
    record.confirmed = true;
    record.confirmed_at = Some(now);
    let codes = generate_recovery_codes()?;
    install_recovery_codes(record, &codes, now)?;
    Ok(codes)
}

pub fn regenerate_recovery_codes(
    auth: &mut AuthStore,
    account_id: &str,
    now: u64,
) -> Result<Vec<String>, ApiError> {
    let Some(record) = auth
        .mfa
        .get_mut(account_id)
        .filter(|record| record.confirmed)
    else {
        return Err(ApiError::conflict(
            "mfa_not_enabled",
            "two-step verification is not enabled for this account",
        ));
    };
    let codes = generate_recovery_codes()?;
    install_recovery_codes(record, &codes, now)?;
    Ok(codes)
}

fn generate_recovery_codes() -> Result<Vec<String>, ApiError> {
    let mut codes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    for _ in 0..RECOVERY_CODE_COUNT {
        let mut bytes = [0u8; RECOVERY_CODE_BYTES];
        getrandom::fill(&mut bytes)
            .map_err(|_| ApiError::internal("the system random source is unavailable"))?;
        let encoded = base32_encode(&bytes);
        codes.push(format!(
            "{}-{}-{}-{}",
            &encoded[0..4],
            &encoded[4..8],
            &encoded[8..12],
            &encoded[12..16]
        ));
    }
    Ok(codes)
}

fn install_recovery_codes(
    record: &mut MfaRecord,
    codes: &[String],
    now: u64,
) -> Result<(), ApiError> {
    let mut hashes = Vec::with_capacity(codes.len());
    for code in codes {
        let normalized = normalize_recovery_code(code).ok_or_else(|| {
            ApiError::internal("a generated recovery code could not be normalized")
        })?;
        hashes.push(RecoveryCode {
            hash: sha256_hex(normalized.as_bytes()),
            used_at: None,
        });
    }
    record.recovery_codes = hashes;
    record.recovery_generated_at = Some(now);
    Ok(())
}

/// Normalize a recovery code to its 16-character uppercase base32 form.
pub fn normalize_recovery_code(input: &str) -> Option<String> {
    let normalized: String = input
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    if normalized.len() != RECOVERY_CODE_CHARS {
        return None;
    }
    let valid = normalized
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || (b'2'..=b'7').contains(&byte));
    valid.then_some(normalized)
}

pub fn verify_factor(record: &mut MfaRecord, code: &str, now: u64) -> Result<(), ApiError> {
    if let Some(step) = totp::verify(&record.secret, code, now, record.last_used_step) {
        record.last_used_step = Some(step);
        return Ok(());
    }
    if consume_recovery_code(record, code, now) {
        return Ok(());
    }
    Err(code_error())
}

pub fn verify_totp(record: &mut MfaRecord, code: &str, now: u64) -> bool {
    match totp::verify(&record.secret, code, now, record.last_used_step) {
        Some(step) => {
            record.last_used_step = Some(step);
            true
        }
        None => false,
    }
}

/// Consume one unused recovery code. A code that was already used never
/// matches again, and concurrent consumption is serialized by the store lock.
pub fn consume_recovery_code(record: &mut MfaRecord, input: &str, now: u64) -> bool {
    let Some(normalized) = normalize_recovery_code(input) else {
        return false;
    };
    let hash = sha256_hex(normalized.as_bytes());
    for code in record.recovery_codes.iter_mut() {
        if code.used_at.is_none() && constant_time_eq(code.hash.as_bytes(), hash.as_bytes()) {
            code.used_at = Some(now);
            return true;
        }
    }
    false
}

/// Result of checking a second factor for an already authenticated flow.
pub enum FactorResult {
    NotRequired,
    Missing,
    Totp,
    Recovery,
}

/// Verify the second factor for an account inside a store transaction. A
/// recovery code is consumed at most once; an empty factor when MFA is enabled
/// returns `Missing` so callers can answer `mfa_required` without counting a
/// failed attempt.
pub fn verify_second_factor_in(
    auth: &mut AuthStore,
    account_id: &str,
    code: &str,
    recovery_code: &str,
    now: u64,
) -> Result<FactorResult, ApiError> {
    let confirmed = auth
        .mfa
        .get(account_id)
        .is_some_and(|record| record.confirmed);
    if !confirmed {
        return Ok(FactorResult::NotRequired);
    }
    if code.trim().is_empty() && recovery_code.trim().is_empty() {
        return Ok(FactorResult::Missing);
    }
    let record = auth.mfa.get_mut(account_id).ok_or_else(code_error)?;
    if !recovery_code.trim().is_empty() {
        if consume_recovery_code(record, recovery_code, now) {
            return Ok(FactorResult::Recovery);
        }
        return Err(code_error());
    }
    let code = code.trim();
    if code.len() == totp::DIGITS as usize && code.bytes().all(|byte| byte.is_ascii_digit()) {
        if verify_totp(record, code, now) {
            return Ok(FactorResult::Totp);
        }
        return Err(code_error());
    }
    if consume_recovery_code(record, code, now) {
        return Ok(FactorResult::Recovery);
    }
    Err(code_error())
}

pub fn create_challenge(
    auth: &mut AuthStore,
    account_id: &str,
    label: &str,
    now: u64,
) -> Result<(String, MfaChallenge), ApiError> {
    auth.mfa_challenges
        .retain(|challenge| challenge.expires_at > now);
    let mut owned: Vec<(u64, String)> = auth
        .mfa_challenges
        .iter()
        .filter(|challenge| challenge.account_id == account_id)
        .map(|challenge| (challenge.created_at, challenge.id.clone()))
        .collect();
    if owned.len() >= MAX_CHALLENGES_PER_ACCOUNT {
        owned.sort();
        let excess = owned.len() + 1 - MAX_CHALLENGES_PER_ACCOUNT;
        let drop: std::collections::HashSet<String> =
            owned.into_iter().take(excess).map(|(_, id)| id).collect();
        auth.mfa_challenges
            .retain(|challenge| !drop.contains(&challenge.id));
    }
    let raw = random_token("mc", 32)?;
    let challenge = MfaChallenge {
        id: random_token("mfa", 12)?,
        account_id: account_id.to_string(),
        token_hash: sha256_hex(raw.as_bytes()),
        created_at: now,
        expires_at: now.saturating_add(CHALLENGE_TTL_SECONDS),
        attempts: 0,
        label: label
            .chars()
            .filter(|ch| !ch.is_control())
            .take(80)
            .collect(),
    };
    auth.mfa_challenges.push(challenge.clone());
    Ok((raw, challenge))
}

pub fn find_challenge(auth: &AuthStore, raw_token: &str) -> Option<usize> {
    if raw_token.is_empty() || raw_token.len() > 512 {
        return None;
    }
    let hash = sha256_hex(raw_token.as_bytes());
    auth.mfa_challenges
        .iter()
        .position(|challenge| constant_time_eq(challenge.token_hash.as_bytes(), hash.as_bytes()))
}

pub fn code_error() -> ApiError {
    ApiError::unauthorized("the authentication code is incorrect or was already used")
}
