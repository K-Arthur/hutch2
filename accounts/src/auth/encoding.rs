//! Encoding and comparison helpers for authentication: RFC 4648 base32 for
//! TOTP secrets and recovery codes, percent-encoding for `otpauth://` labels,
//! and constant-time byte comparison for user-supplied secrets.

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Encode bytes as unpadded uppercase base32.
pub fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// Decode unpadded (or padded) uppercase or lowercase base32. Returns `None`
/// for invalid characters, empty input or truncated encodings.
pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }
    let mut out = Vec::with_capacity(trimmed.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for ch in trimmed.chars() {
        if ch == '=' {
            continue;
        }
        let value = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u8) - b'A',
            '2'..='7' => (ch as u8) - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    if bits >= 5 {
        return None;
    }
    Some(out)
}

/// Percent-encode all bytes except RFC 3986 unreserved characters.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Compare two byte strings without short-circuiting on the first difference.
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_round_trips_and_rejects_malformed_input() {
        for length in [1usize, 5, 10, 16, 20, 32] {
            let bytes: Vec<u8> = (0..length).map(|i| (i * 37 + 11) as u8).collect();
            let encoded = base32_encode(&bytes);
            assert_eq!(base32_decode(&encoded).as_deref(), Some(bytes.as_slice()));
            assert_eq!(
                base32_decode(&encoded.to_ascii_lowercase()).as_deref(),
                Some(bytes.as_slice())
            );
        }
        assert!(base32_decode("").is_none());
        assert!(base32_decode("!!!!").is_none());
        assert!(base32_decode("A").is_none());
    }

    #[test]
    fn percent_encoding_escapes_reserved_characters() {
        assert_eq!(
            percent_encode("Hutch:you@example.com"),
            "Hutch%3Ayou%40example.com"
        );
        assert_eq!(percent_encode("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn constant_time_eq_matches_only_identical_bytes() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"secre"));
    }
}
