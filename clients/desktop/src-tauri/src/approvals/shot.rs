//! Approval pictures for the desktop card. Binary stays on loopback; the
//! webview receives a data URI and never a file path.

use std::time::Duration;

use serde_json::Value;

use crate::channel::DaemonClient;

const SHOT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_SHOT_BYTES: usize = 8 * 1024 * 1024;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(third & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Attaches `computer.screenshot.data_uri` to each computer card that has a
/// readable picture. A missing or refused picture leaves the card without it.
pub fn attach(client: &DaemonClient, cards: &mut [Value]) {
    for card in cards {
        if card.get("kind").and_then(Value::as_str) != Some("computer") {
            continue;
        }
        let Some(id) = card.get("id").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        let Some(shot) = card
            .get_mut("computer")
            .and_then(|computer| computer.get_mut("screenshot"))
            .filter(|shot| shot.is_object())
        else {
            continue;
        };
        let path = format!("/v1/approvals/{id}/screenshot");
        let Ok((mime, bytes)) = client.get_bytes(&path, SHOT_TIMEOUT) else {
            continue;
        };
        if !mime.eq_ignore_ascii_case("image/png") || bytes.len() > MAX_SHOT_BYTES {
            continue;
        }
        if let Some(map) = shot.as_object_mut() {
            map.insert(
                "data_uri".to_string(),
                Value::String(format!("data:image/png;base64,{}", base64(&bytes))),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[251, 255, 254]), "+//+");
    }
}
