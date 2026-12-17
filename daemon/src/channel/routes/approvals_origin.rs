//! Origin and signature checks for approval decisions (S3.2).
//!
//! `decided_by: "phone"` is earned by a valid Ed25519 signature from a device
//! key currently in the live device registry, not by the `X-Hutch-Client`
//! header. The header alone is refused; a valid signature binds the approval
//! id, decision, device id, timestamp and nonce so a replayed or forged
//! decision fails closed before `PolicyQueue::decide_with_rule` is reached.

use std::sync::Arc;

use crate::channel::{ChannelState, http::Request};
use crate::push::{
    MAX_SKEW_MS, canonical_approval_message, check_timestamp, validate_nonce, verify_signature,
};
use crate::time::unix_millis;

use super::super::problem::Problem;
use super::supervisor;

const SIGNATURE_HEADERS: [&str; 4] = [
    "x-hutch-device-id",
    "x-hutch-timestamp",
    "x-hutch-nonce",
    "x-hutch-signature",
];

#[derive(Clone, Debug)]
pub(super) struct DecisionOrigin {
    pub decided_by: &'static str,
    pub nonce_key: Option<String>,
}

/// Validate the optional client header value before any other work. Only
/// `android` was ever accepted; any signature claim is checked separately.
pub(super) fn check_client_header(request: &Request) -> Result<(), Problem> {
    match request.header("x-hutch-client") {
        None => Ok(()),
        Some(value) if value.eq_ignore_ascii_case("android") => Ok(()),
        Some(_) => Err(Problem::new(
            "invalid_client",
            "X-Hutch-Client must be android when present",
        )),
    }
}

/// Resolve who decided this approval. Unsigned generic requests stay
/// `client`; any phone claim or signature header goes through verification.
pub(super) fn resolve(
    state: &Arc<ChannelState>,
    request: &Request,
    approval_id: &str,
    decision: &str,
) -> Result<DecisionOrigin, Problem> {
    let claims_phone = request
        .header("x-hutch-client")
        .is_some_and(|value| value.eq_ignore_ascii_case("android"));
    let has_signing_header = SIGNATURE_HEADERS
        .iter()
        .any(|name| request.header(name).is_some());
    if !claims_phone && !has_signing_header {
        return Ok(DecisionOrigin {
            decided_by: "client",
            nonce_key: None,
        });
    }
    let signature = signed_parts(request)?;
    let now = now_millis();
    check_timestamp(signature.timestamp, now)
        .map_err(|message| Problem::new("phone_signature_invalid", message))?;
    validate_nonce(signature.nonce)
        .map_err(|message| Problem::new("phone_signature_invalid", message))?;
    let public_key = paired_public_key(state, signature.device_id)?;
    let message = canonical_approval_message(
        approval_id,
        decision,
        signature.device_id,
        signature.timestamp.trim(),
        signature.nonce,
    );
    verify_signature(&public_key, message.as_bytes(), signature.signature)
        .map_err(|message| Problem::new("phone_signature_invalid", message))?;
    let key = format!("{}:{}", signature.device_id, signature.nonce);
    check_nonce(state, &key, now)?;
    Ok(DecisionOrigin {
        decided_by: "phone",
        nonce_key: Some(key),
    })
}

struct SignedParts<'a> {
    device_id: &'a str,
    timestamp: &'a str,
    nonce: &'a str,
    signature: &'a str,
}

fn signed_parts(request: &Request) -> Result<SignedParts<'_>, Problem> {
    let missing = || {
        Problem::new(
            "phone_signature_required",
            "a signed phone decision is required",
        )
    };
    let device_id = request.header("x-hutch-device-id").ok_or_else(missing)?;
    let timestamp = request.header("x-hutch-timestamp").ok_or_else(missing)?;
    let nonce = request.header("x-hutch-nonce").ok_or_else(missing)?;
    let signature = request.header("x-hutch-signature").ok_or_else(missing)?;
    if device_id.is_empty() || device_id.len() > 80 {
        return Err(Problem::new(
            "phone_signature_invalid",
            "the device id is malformed",
        ));
    }
    Ok(SignedParts {
        device_id,
        timestamp,
        nonce,
        signature,
    })
}

fn paired_public_key(state: &Arc<ChannelState>, device_id: &str) -> Result<String, Problem> {
    let push = {
        let supervisor =
            supervisor(state).map_err(|error| Problem::new("push_registry_unavailable", error))?;
        supervisor.push()
    };
    let device = push
        .device(device_id)
        .map_err(|message| Problem::new("push_registry_unavailable", message))?
        .ok_or_else(|| {
            Problem::new(
                "phone_device_not_paired",
                "this device is not paired or was removed",
            )
        })?;
    device.public_key.ok_or_else(|| {
        Problem::new(
            "phone_device_not_paired",
            "this device has no paired signing key",
        )
    })
}

fn check_nonce(state: &Arc<ChannelState>, key: &str, now: i128) -> Result<(), Problem> {
    let mut cache = state.decision_nonces.lock().map_err(|_| {
        Problem::new(
            "decision_replay_unavailable",
            "the replay cache is unavailable",
        )
    })?;
    cache.retain(|_, expires| *expires > now);
    if cache.contains_key(key) {
        return Err(Problem::new(
            "decision_replayed",
            "this signed decision was already submitted",
        ));
    }
    Ok(())
}

/// Remember a successfully applied signed decision so its exact signature and
/// nonce cannot be submitted again inside or after the freshness window.
pub(super) fn record_nonce(
    state: &Arc<ChannelState>,
    origin: &DecisionOrigin,
) -> Result<(), String> {
    let Some(key) = &origin.nonce_key else {
        return Ok(());
    };
    let now = now_millis();
    let expiry = now.saturating_add(MAX_SKEW_MS * 2);
    state
        .decision_nonces
        .lock()
        .map_err(|_| "the replay cache is unavailable".to_string())?
        .insert(key.clone(), expiry);
    Ok(())
}

fn now_millis() -> i128 {
    i128::try_from(unix_millis()).unwrap_or(i128::MAX)
}
