//! Byte and header encodings used by the mail providers and MIME code.

const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with `=` padding. `wrap` adds CRLF every 76 characters.
pub fn base64_encode(bytes: &[u8], wrap: bool) -> String {
    let mut raw = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        raw.push(char::from(STANDARD[((triple >> 18) & 0x3f) as usize]));
        raw.push(char::from(STANDARD[((triple >> 12) & 0x3f) as usize]));
        raw.push(if chunk.len() > 1 {
            char::from(STANDARD[((triple >> 6) & 0x3f) as usize])
        } else {
            '='
        });
        raw.push(if chunk.len() > 2 {
            char::from(STANDARD[(triple & 0x3f) as usize])
        } else {
            '='
        });
    }
    if !wrap {
        return raw;
    }
    let mut out = String::with_capacity(raw.len() + raw.len() / 76 * 2);
    for (index, chunk) in raw.as_bytes().chunks(76).enumerate() {
        if index > 0 {
            out.push_str("\r\n");
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
    out
}

/// Decode standard or URL-safe base64, ignoring whitespace.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("base64 value contains an invalid character".to_string()),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

/// Decode RFC 2047 encoded words in a header value; unknown words stay text.
pub fn decode_header(value: &str) -> String {
    let trimmed = value.trim();
    if !trimmed.contains("=?") {
        return trimmed.to_string();
    }
    let mut out = String::new();
    let mut rest = trimmed;
    while let Some(start) = rest.find("=?") {
        out.push_str(&rest[..start]);
        let candidate = &rest[start + 2..];
        let Some(end) = candidate.find("?=") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let word = &rest[start..start + end + 4];
        let decoded = decode_word(&candidate[..end]);
        match decoded {
            Some(text) => out.push_str(&text),
            None => out.push_str(word),
        }
        rest = &rest[start + end + 4..];
        // RFC 2047: linear whitespace between adjacent encoded words is removed.
        if rest.starts_with(' ') && decoded_adjacent(rest.trim_start()) {
            rest = rest.trim_start();
        }
    }
    out.push_str(rest);
    out
}

fn decoded_adjacent(rest: &str) -> bool {
    rest.starts_with("=?")
}

fn decode_word(body: &str) -> Option<String> {
    let (charset, rest) = body.split_once('?')?;
    let (encoding, payload) = rest.split_once('?')?;
    let bytes = match encoding.to_ascii_uppercase().as_str() {
        "B" => base64_decode(payload).ok()?,
        "Q" => decode_q(payload),
        _ => return None,
    };
    Some(decode_text(&bytes, charset))
}

fn decode_q(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'_' {
            out.push(b' ');
            index += 1;
        } else if bytes[index] == b'=' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            match hex.and_then(|value| u8::from_str_radix(value, 16).ok()) {
                Some(byte) => {
                    out.push(byte);
                    index += 3;
                }
                None => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    out
}

/// Decode bytes with a conservative charset map; unknown charsets stay UTF-8.
pub fn decode_text(bytes: &[u8], charset: &str) -> String {
    let name = charset.trim().to_ascii_lowercase();
    match name.as_str() {
        "iso-8859-1" | "latin1" | "latin-1" | "us-ascii" | "windows-1252" | "cp1252" => {
            latin1(bytes)
        }
        _ => String::from_utf8_lossy(bytes).to_string(),
    }
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// Encode a header value when it has non-ASCII or control characters.
pub fn encode_header(value: &str) -> String {
    let clean: String = value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n'))
        .collect();
    if clean.is_ascii() && !clean.contains("=?") {
        return clean;
    }
    format!("=?utf-8?B?{}?=", base64_encode(clean.as_bytes(), false))
}

/// Percent-encode for URL path segments and query values.
pub fn url_encode(value: &str) -> String {
    crate::subscription::encoding::percent_encode(value)
}

/// OAuth PKCE S256 challenge for a verifier.
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = crate::sha256::digest_bytes(verifier.as_bytes());
    crate::subscription::encoding::base64url(&digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_binary_and_wraps_lines() {
        let data = b"hello \xff world";
        let encoded = base64_encode(data, true);
        assert_eq!(base64_decode(&encoded).expect("decode"), data.to_vec());
        let long = vec![b'a'; 100];
        assert!(base64_encode(&long, true).contains("\r\n"));
    }

    #[test]
    fn rfc2047_words_decode_and_headers_stay_injected_free() {
        assert_eq!(decode_header("=?utf-8?B?SGVsbG8=?="), "Hello");
        assert_eq!(
            decode_header("=?utf-8?Q?Caf=C3=A9_au_lait?="),
            "Café au lait"
        );
        assert_eq!(
            encode_header("Résumé\r\nBcc: x"),
            "=?utf-8?B?UsOpc3Vtw6lCY2M6IHg=?="
        );
        assert!(!encode_header("ok").contains('\n'));
    }

    #[test]
    fn pkce_matches_rfc_7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
