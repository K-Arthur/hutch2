//! Content-free S3.6 payload shape, keyed ids, collapse topics and padding.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Fixed plaintext body sizes. The smallest bucket that fits is chosen so the
/// ciphertext length does not reveal which event kind fired.
pub const FIXED_BODY_SIZES: [usize; 3] = [512, 1024, 2048];
const PAYLOAD_VERSION: u8 = 1;
const ID_DOMAIN: &str = "hutch-push-v1";
const TOPIC_DOMAIN: &str = "hutch-push-topic-v1";
const PADDING_DELIMITER: u8 = 0x02;

/// The whole plaintext inside the encrypted push. Counts, times, keyed ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentFreePayload {
    pub v: u8,
    pub state: String,
    pub counts: Counts,
    pub times: Times,
    pub ids: Ids,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    pub pending: u32,
    pub working: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Times {
    pub issued_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ids {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

impl ContentFreePayload {
    /// Build the approval-park payload for one approval and run id.
    pub fn approval(
        auth_secret: &[u8; 16],
        approval_id: &str,
        run_id: &str,
        issued_at: &str,
        expires_at: Option<&str>,
    ) -> Self {
        Self {
            v: PAYLOAD_VERSION,
            state: "needs_you".to_string(),
            counts: Counts {
                pending: 1,
                working: 0,
            },
            times: Times {
                issued_at: issued_at.to_string(),
                expires_at: expires_at.map(str::to_string),
            },
            ids: Ids {
                approval: Some(keyed_id(auth_secret, "approval", approval_id)),
                run: Some(keyed_id(auth_secret, "run", run_id)),
            },
        }
    }

    /// Validate the version and the keyed-id prefixes before use.
    pub fn validate(&self) -> Result<(), String> {
        if self.v != PAYLOAD_VERSION {
            return Err(format!(
                "unsupported content-free payload version {}",
                self.v
            ));
        }
        if self.state != "needs_you" && self.state != "working" && self.state != "idle" {
            return Err("the content-free payload state is unknown".to_string());
        }
        validate_ref(self.ids.approval.as_deref(), "hapv_")?;
        validate_ref(self.ids.run.as_deref(), "hrun_")?;
        Ok(())
    }
}

fn validate_ref(value: Option<&str>, prefix: &str) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    let Some(hex) = value.strip_prefix(prefix) else {
        return Err("a keyed id has the wrong prefix".to_string());
    };
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("a keyed id is not a 256-bit hex reference".to_string());
    }
    Ok(())
}

/// HMAC-SHA-256 keyed id in the S3.6 reference family (`hapv_` / `hrun_`).
pub fn keyed_id(auth_secret: &[u8; 16], kind: &str, raw_id: &str) -> String {
    let prefix = match kind {
        "approval" => "hapv_",
        "run" => "hrun_",
        _ => "hkey_",
    };
    let mut mac = HmacSha256::new_from_slice(auth_secret).expect("HMAC accepts any key length");
    mac.update(format!("{ID_DOMAIN}:{kind}:{raw_id}").as_bytes());
    format!("{prefix}{}", hex(&mac.finalize().into_bytes()))
}

/// Constant-time comparison of a keyed id against a raw id.
pub fn matches_keyed_id(auth_secret: &[u8; 16], kind: &str, reference: &str, raw_id: &str) -> bool {
    let expected = keyed_id(auth_secret, kind, raw_id);
    constant_time_eq(expected.as_bytes(), reference.as_bytes())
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

/// Collapse topic: truncated HMAC-SHA-256 of the dedup key under the
/// per-subscription auth secret, URL-safe base64 (22 chars).
pub fn collapse_topic(auth_secret: &[u8; 16], dedup_key: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(auth_secret).expect("HMAC accepts any key length");
    mac.update(format!("{TOPIC_DOMAIN}:{dedup_key}").as_bytes());
    let bytes = mac.finalize().into_bytes();
    URL_SAFE_NO_PAD.encode(&bytes[..16])
}

/// Encode the payload to compact JSON and pad it to a fixed body size.
pub fn encode_payload(payload: &ContentFreePayload) -> Result<Vec<u8>, String> {
    payload.validate()?;
    let json = serde_json::to_vec(payload)
        .map_err(|error| format!("cannot encode the content-free payload: {error}"))?;
    pad_to_fixed_size(&json)
}

/// Strip the fixed padding and parse the payload strictly.
pub fn decode_payload(padded: &[u8]) -> Result<ContentFreePayload, String> {
    let plaintext = unpad_fixed_size(padded)?;
    let payload: ContentFreePayload = serde_json::from_slice(&plaintext)
        .map_err(|_| "the content-free payload is malformed".to_string())?;
    payload.validate()?;
    Ok(payload)
}

/// Pad plaintext to one of [`FIXED_BODY_SIZES`] with 0x02 then zero bytes.
pub fn pad_to_fixed_size(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let needed = plaintext.len() + 1;
    let size = FIXED_BODY_SIZES
        .iter()
        .copied()
        .find(|size| *size >= needed)
        .ok_or_else(|| {
            "the content-free payload exceeds the largest fixed body size".to_string()
        })?;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(plaintext);
    out.push(PADDING_DELIMITER);
    out.resize(size, 0);
    Ok(out)
}

/// Remove RFC 8291/8188 padding: trailing zero bytes then one 0x02 delimiter.
pub fn unpad_fixed_size(padded: &[u8]) -> Result<Vec<u8>, String> {
    let Some(index) = padded.iter().rposition(|byte| *byte != 0) else {
        return Err("the padded payload is empty".to_string());
    };
    if padded[index] != PADDING_DELIMITER {
        return Err("the padding delimiter is missing".to_string());
    }
    if !FIXED_BODY_SIZES.contains(&padded.len()) {
        return Err("the padded payload length is not a fixed body size".to_string());
    }
    Ok(padded[..index].to_vec())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}
