//! Byte encodings the sign-in flow needs: unpadded base64url for PKCE and
//! JWTs, percent-encoding for the authorize URL and form bodies, and OS
//! randomness for state, nonce and verifier values.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        let symbols = chunk.len() + 1;
        for index in 0..symbols {
            let shift = 18 - 6 * index;
            out.push(char::from(ALPHABET[((triple >> shift) & 0x3f) as usize]));
        }
    }
    out
}

pub fn base64url_decode(text: &str) -> Result<Vec<u8>, String> {
    let trimmed = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(trimmed.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for character in trimmed.bytes() {
        let value = match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return Err("value is not base64url".to_string()),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if bits >= 6 {
        return Err("base64url value has a dangling symbol".to_string());
    }
    Ok(out)
}

/// RFC 3986 unreserved characters pass through; everything else is escaped.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = value
                    .get(index + 1..index + 3)
                    .ok_or_else(|| "truncated percent escape".to_string())?;
                let byte = u8::from_str_radix(hex, 16)
                    .map_err(|_| "invalid percent escape".to_string())?;
                out.push(byte);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "percent-decoded value is not UTF-8".to_string())
}

pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", percent_encode(name), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn parse_query(query: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.push((percent_decode(name)?, percent_decode(value)?));
    }
    Ok(out)
}

/// Fresh OS randomness. There is no weak fallback: without an OS source the
/// sign-in refuses to start rather than mint guessable PKCE or state values.
pub fn random_bytes(count: usize) -> Result<Vec<u8>, String> {
    os_random(count)
}

#[cfg(unix)]
fn os_random(count: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = vec![0u8; count];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|error| format!("cannot read OS randomness: {error}"))?;
    Ok(bytes)
}

#[cfg(not(unix))]
fn os_random(_count: usize) -> Result<Vec<u8>, String> {
    Err("subscription sign-in needs an OS randomness source this build does not wire on this platform"
        .to_string())
}

pub fn random_token(count: usize) -> Result<String, String> {
    random_bytes(count).map(|bytes| base64url(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_rfc_4648_vectors_without_padding() {
        let cases = [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in cases {
            assert_eq!(base64url(plain.as_bytes()), encoded);
            assert_eq!(base64url_decode(encoded).expect("decode"), plain.as_bytes());
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert!(base64url_decode("a").is_err());
        assert!(base64url_decode("ab$c").is_err());
    }

    #[test]
    fn percent_encoding_round_trips_reserved_characters() {
        let value = "openid profile&x=1/é";
        let encoded = percent_encode(value);
        assert_eq!(encoded, "openid%20profile%26x%3D1%2F%C3%A9");
        assert_eq!(percent_decode(&encoded).expect("decode"), value);
        let parsed = parse_query("code=a%2Bb&state=x+y&empty").expect("query");
        assert_eq!(parsed[0], ("code".to_string(), "a+b".to_string()));
        assert_eq!(parsed[1], ("state".to_string(), "x y".to_string()));
        assert_eq!(parsed[2], ("empty".to_string(), String::new()));
        assert!(percent_decode("%4").is_err());
    }

    #[test]
    fn random_tokens_are_fresh() {
        let first = random_token(32).expect("random");
        let second = random_token(32).expect("random");
        assert_eq!(first.len(), 43);
        assert_ne!(first, second);
    }
}
