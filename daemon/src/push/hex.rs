//! Lowercase hex encoding for public keys, signatures and pairing secrets.
//!
//! Hex keeps the device registry and HTTP headers dependency-free and easy to
//! validate strictly: odd lengths, whitespace and non-ASCII are refused.

const MAX_HEX_LEN: usize = 4096;

/// Encode bytes as lowercase hex.
pub fn encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Decode strict hex and return the bytes. Uppercase is accepted and folded to
/// the same bytes; any other character or an odd length is refused.
pub fn decode(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_HEX_LEN || !bytes.len().is_multiple_of(2) {
        return Err("the value is not valid hex".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let high = nibble(pair[0]).ok_or_else(|| "the value is not valid hex".to_string())?;
        let low = nibble(pair[1]).ok_or_else(|| "the value is not valid hex".to_string())?;
        out.push((high << 4) | low);
    }
    Ok(out)
}

/// Normalize a hex value to lowercase after strict validation.
pub fn normalize(text: &str) -> Result<String, String> {
    decode(text).map(|bytes| encode(&bytes))
}

/// True when the text is a fixed-length lowercase/uppercase hex value with the
/// requested byte length.
pub fn is_hex_bytes(text: &str, bytes: usize) -> bool {
    text.len() == bytes * 2 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_bad_hex() {
        assert_eq!(encode(&[0x00, 0xab, 0xff]), "00abff");
        assert_eq!(decode("00ABff").expect("decode"), vec![0x00, 0xab, 0xff]);
        assert_eq!(normalize("00ABff").expect("normalize"), "00abff");
        assert!(decode("").is_err());
        assert!(decode("abc").is_err());
        assert!(decode("zz").is_err());
        assert!(decode("00 11").is_err());
        assert!(is_hex_bytes("00abff", 3));
        assert!(!is_hex_bytes("00ab", 3));
    }
}
