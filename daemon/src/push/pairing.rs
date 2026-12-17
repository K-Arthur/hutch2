//! Short-lived single-use pairing sessions for QR phone pairing.
//!
//! A session stores only the SHA-256 hash of its code. Codes are 10 characters
//! of Crockford base32 from the OS random source (50 bits), expire after 120
//! seconds, burn after five wrong attempts and can be consumed exactly once.
//! Starting a new session replaces any previous pending session.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::time::{add_seconds, now_rfc3339, unix_millis};

use super::hex;

/// Lifetime of a pairing session in seconds.
pub const PAIRING_TTL_SECONDS: u64 = 120;
const MAX_ATTEMPTS: u32 = 5;
const CODE_LEN: usize = 10;
const SESSION_BYTES: usize = 16;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingError {
    SessionNotFound,
    SessionExpired,
    SessionUsed,
    SessionLocked,
    CodeInvalid,
    EntropyUnavailable,
    Unavailable,
}

impl PairingError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::SessionNotFound => "pairing_session_not_found",
            Self::SessionExpired => "pairing_session_expired",
            Self::SessionUsed => "pairing_session_used",
            Self::SessionLocked => "pairing_session_locked",
            Self::CodeInvalid => "pairing_code_invalid",
            Self::EntropyUnavailable => "pairing_entropy_unavailable",
            Self::Unavailable => "pairing_unavailable",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::SessionNotFound => 404,
            Self::SessionExpired => 410,
            Self::SessionUsed => 409,
            Self::SessionLocked => 403,
            Self::CodeInvalid => 403,
            Self::EntropyUnavailable | Self::Unavailable => 503,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::SessionNotFound => "no such pairing session; start a new pairing on the desktop",
            Self::SessionExpired => "the pairing code expired; start a new pairing on the desktop",
            Self::SessionUsed => "the pairing code was already used",
            Self::SessionLocked => {
                "too many wrong pairing codes; start a new pairing on the desktop"
            }
            Self::CodeInvalid => "the pairing code is not correct",
            Self::EntropyUnavailable => "the system random source is unavailable",
            Self::Unavailable => "the pairing state is unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingSessionView {
    pub session_id: String,
    pub code: String,
    pub expires_at: String,
}

impl PairingSessionView {
    pub fn to_json(&self, qr_payload: &str, qr_svg: Option<&str>) -> Json {
        Json::object(vec![
            ("session_id", Json::string(&self.session_id)),
            ("code", Json::string(&self.code)),
            ("expires_at", Json::string(&self.expires_at)),
            ("qr", Json::string(qr_payload)),
            ("qr_svg", qr_svg.map(Json::string).unwrap_or(Json::Null)),
        ])
    }
}

struct Session {
    code_sha256: String,
    expires_at_ms: u128,
    attempts: u32,
    used: bool,
}

pub struct PairingSessions {
    sessions: Mutex<HashMap<String, Session>>,
}

impl Default for PairingSessions {
    fn default() -> Self {
        Self::new()
    }
}

impl PairingSessions {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Create one pairing session. Starting a new one replaces all pending
    /// sessions so an old code cannot be used after the desktop refreshes.
    pub fn create(&self, ttl_seconds: u64) -> Result<PairingSessionView, PairingError> {
        let session_id = random_bytes(SESSION_BYTES).map(|bytes| hex::encode(&bytes))?;
        let code = pairing_code()?;
        let now = unix_millis();
        let expires_ms = now + u128::from(ttl_seconds) * 1000;
        let now_text = now_rfc3339();
        let expires_at = add_seconds(&now_text, ttl_seconds).unwrap_or_else(|| now_text.clone());
        let session = Session {
            code_sha256: sha256_hex(code.as_bytes()),
            expires_at_ms: expires_ms,
            attempts: 0,
            used: false,
        };
        let mut sessions = self.lock()?;
        sessions.clear();
        sessions.insert(session_id.clone(), session);
        Ok(PairingSessionView {
            session_id,
            code,
            expires_at,
        })
    }

    /// Verify and consume a code. Use is recorded before the device registry
    /// write, so a crash or a rejected device body cannot leave a live code.
    pub fn consume(&self, session_id: &str, code: &str) -> Result<(), PairingError> {
        let mut sessions = self.lock()?;
        let now = unix_millis();
        let session = sessions
            .get_mut(session_id)
            .ok_or(PairingError::SessionNotFound)?;
        if session.used {
            return Err(PairingError::SessionUsed);
        }
        if now >= session.expires_at_ms {
            session.used = true;
            return Err(PairingError::SessionExpired);
        }
        if session.attempts >= MAX_ATTEMPTS {
            return Err(PairingError::SessionLocked);
        }
        let candidate = sha256_hex(code.trim().as_bytes());
        if !constant_time_eq(session.code_sha256.as_bytes(), candidate.as_bytes()) {
            session.attempts += 1;
            if session.attempts >= MAX_ATTEMPTS {
                return Err(PairingError::SessionLocked);
            }
            return Err(PairingError::CodeInvalid);
        }
        session.used = true;
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<String, Session>>, PairingError> {
        self.sessions.lock().map_err(|_| PairingError::Unavailable)
    }
}

/// Build the QR payload the desktop renders and the phone parses. The
/// loopback bearer is not in the payload; the proof app uses its token field.
pub fn qr_payload(base_url: &str, view: &PairingSessionView) -> String {
    format!(
        "hutch-pairing-v1|{}|{}|{}",
        base_url, view.session_id, view.code
    )
}

/// Parse a QR payload into (base_url, session_id, code).
pub fn parse_qr_payload(payload: &str) -> Result<(String, String, String), String> {
    let parts: Vec<&str> = payload.trim().split('|').collect();
    if parts.len() != 4 || parts[0] != "hutch-pairing-v1" {
        return Err("the pairing payload is not a hutch-pairing-v1 code".to_string());
    }
    let valid = |value: &str| {
        !value.is_empty()
            && value.len() <= 4096
            && !value.chars().any(char::is_control)
            && !value.contains(' ')
    };
    if !parts.iter().skip(1).all(|part| valid(part)) {
        return Err("the pairing payload has an invalid field".to_string());
    }
    Ok((
        parts[1].to_string(),
        parts[2].to_string(),
        parts[3].to_string(),
    ))
}

/// Render the pairing payload as a QR SVG when the local `qrencode` tool is
/// available. The payload stays in the response either way, so a machine
/// without the tool still pairs. Local output is size-capped and must look
/// like an SVG document.
pub fn qr_svg(payload: &str) -> Option<String> {
    let output = std::process::Command::new("qrencode")
        .args(["-t", "SVG", "-o", "-", payload])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > 131_072 {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (trimmed.starts_with("<?xml") && trimmed.contains("<svg") && trimmed.ends_with("</svg>"))
        .then(|| trimmed.to_string())
}

fn pairing_code() -> Result<String, PairingError> {
    let bytes = random_bytes(CODE_LEN)?;
    let code = bytes
        .iter()
        .map(|byte| ALPHABET[usize::from(byte & 0x1f)] as char)
        .collect();
    Ok(code)
}

fn random_bytes(len: usize) -> Result<Vec<u8>, PairingError> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(|_| PairingError::EntropyUnavailable)?;
    Ok(bytes)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}
