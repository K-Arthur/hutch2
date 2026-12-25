//! Image codec helpers without third-party dependencies: standard base64,
//! PNG/JPEG/WebP header dimension parsing, and JPEG EXIF segment stripping.

use super::MAX_IMAGE_BYTES;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) fn decode_base64_checked(text: &str) -> Result<Vec<u8>, String> {
    let compact: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if compact.is_empty() {
        return Err("image_invalid: empty image data".to_string());
    }
    if compact.len() > (MAX_IMAGE_BYTES / 3 + 1) * 4 {
        return Err("image_too_large: encoded image exceeds size limit".to_string());
    }
    decode_base64(&compact)
}

fn decode_base64(compact: &[u8]) -> Result<Vec<u8>, String> {
    if !compact.len().is_multiple_of(4) {
        return Err("image_invalid: base64 length must be a multiple of 4".to_string());
    }
    let mut out = Vec::with_capacity(compact.len() / 4 * 3);
    for (chunk_index, chunk) in compact.chunks(4).enumerate() {
        let last = chunk_index + 1 == compact.len() / 4;
        let mut values = [0u8; 4];
        let mut padding = 0usize;
        for (index, byte) in chunk.iter().copied().enumerate() {
            if byte == b'=' {
                if !last || index < 2 || padding >= 2 || (padding == 1 && index != 3) {
                    return Err("image_invalid: misplaced base64 padding".to_string());
                }
                padding += 1;
                values[index] = 0;
            } else {
                if padding > 0 {
                    return Err("image_invalid: data after base64 padding".to_string());
                }
                values[index] = base64_value(byte)
                    .ok_or_else(|| "image_invalid: base64 has an invalid symbol".to_string())?;
            }
        }
        if padding > 2 {
            return Err("image_invalid: base64 padding is too long".to_string());
        }
        let triple = (u32::from(values[0]) << 18)
            | (u32::from(values[1]) << 12)
            | (u32::from(values[2]) << 6)
            | u32::from(values[3]);
        out.push((triple >> 16) as u8);
        if padding < 2 {
            out.push((triple >> 8) as u8);
        }
        if padding == 0 {
            out.push(triple as u8);
        }
        if out.len() > MAX_IMAGE_BYTES {
            return Err("image_too_large: decoded image exceeds size limit".to_string());
        }
    }
    Ok(out)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub(super) fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(BASE64_ALPHABET[(first >> 2) as usize] as char);
        out.push(BASE64_ALPHABET[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            BASE64_ALPHABET[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            BASE64_ALPHABET[(third & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(super) fn image_dimensions(data: &[u8], mime: &str) -> Result<(u32, u32), String> {
    let dims = match mime {
        "image/png" => png_dimensions(data),
        "image/jpeg" => jpeg_dimensions(data),
        "image/webp" => webp_dimensions(data),
        _ => None,
    };
    let (width, height) =
        dims.ok_or_else(|| format!("image_invalid: image bytes are not a valid {mime} header"))?;
    if width == 0 || height == 0 {
        return Err("image_invalid: image has a zero dimension".to_string());
    }
    if width > super::MAX_IMAGE_SIDE || height > super::MAX_IMAGE_SIDE {
        return Err(format!(
            "image_too_large: {width}x{height} exceeds {}px side limit",
            super::MAX_IMAGE_SIDE
        ));
    }
    Ok((width, height))
}

fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if data.len() < 24 || &data[..8] != SIGNATURE || &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    Some((width, height))
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut index = 2usize;
    while index + 3 < data.len() {
        if data[index] != 0xff {
            index += 1;
            continue;
        }
        let marker = data[index + 1];
        index += 2;
        if marker == 0xff {
            index -= 1;
            continue;
        }
        if marker == 0xd8 || marker == 0xd9 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if index + 2 > data.len() {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([data[index], data[index + 1]]));
        if length < 2 || index + 2 + (length - 2) > data.len() {
            return None;
        }
        let is_sof = matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        );
        if is_sof && length >= 7 && index + 7 <= data.len() {
            let height = u32::from(u16::from_be_bytes([data[index + 3], data[index + 4]]));
            let width = u32::from(u16::from_be_bytes([data[index + 5], data[index + 6]]));
            return Some((width, height));
        }
        index += length;
    }
    None
}

fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    match &data[12..16] {
        b"VP8X" => {
            let width = 1 + u32::from_le_bytes([data[24], data[25], data[26], 0]);
            let height = 1 + u32::from_le_bytes([data[27], data[28], data[29], 0]);
            Some((width, height))
        }
        b"VP8 " => {
            if data[23..26] != [0x9d, 0x01, 0x2a] {
                return None;
            }
            let width = u32::from(u16::from_le_bytes([data[26], data[27]]) & 0x3fff);
            let height = u32::from(u16::from_le_bytes([data[28], data[29]]) & 0x3fff);
            Some((width, height))
        }
        b"VP8L" => {
            if data[20] != 0x2f || data.len() < 25 {
                return None;
            }
            let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
            let width = (bits & 0x3fff) + 1;
            let height = ((bits >> 14) & 0x3fff) + 1;
            Some((width, height))
        }
        _ => None,
    }
}

/// Remove JPEG APP1/Exif segments before outbound encoding.
pub(super) fn strip_jpeg_exif(data: Vec<u8>) -> Vec<u8> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return data;
    }
    let mut out = vec![0xff, 0xd8];
    let mut index = 2usize;
    while index + 4 <= data.len() {
        if data[index] != 0xff {
            break;
        }
        let marker = data[index + 1];
        if marker == 0xda {
            out.extend_from_slice(&data[index..]);
            return out;
        }
        if marker == 0xd8 || marker == 0xd9 || (0xd0..=0xd7).contains(&marker) {
            out.extend_from_slice(&data[index..index + 2]);
            index += 2;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([data[index + 2], data[index + 3]]));
        if length < 2 || index + 2 + length > data.len() {
            return data;
        }
        let payload = &data[index + 4..index + 2 + length];
        let exif = marker == 0xe1 && payload.starts_with(b"Exif\0\0");
        if !exif {
            out.extend_from_slice(&data[index..index + 2 + length]);
        }
        index += 2 + length;
    }
    if index < data.len() {
        out.extend_from_slice(&data[index..]);
    }
    out
}
