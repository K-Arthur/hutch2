use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn header_map(raw: &[u8]) -> BTreeMap<String, String> {
    let (head, _) = split_message(raw);
    let text = String::from_utf8_lossy(head);
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, value)) = fields.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            if !name.is_empty() {
                fields.push((name, value.trim().to_string()));
            }
        }
    }
    let mut map = BTreeMap::new();
    for (name, value) in fields {
        map.entry(name).or_insert(value);
    }
    map
}

pub fn body_text(raw: &[u8]) -> String {
    let headers = header_map(raw);
    let (_, body) = split_message(raw);
    let content_type = headers
        .get("content-type")
        .map(String::as_str)
        .unwrap_or("text/plain");
    let bytes = if content_type.to_ascii_lowercase().starts_with("multipart/") {
        extract_multipart(content_type, body)
    } else {
        body.to_vec()
    };
    let encoding = headers
        .get("content-transfer-encoding")
        .map(String::as_str)
        .unwrap_or("");
    let decoded = decode_transfer(encoding, &bytes);
    let text = String::from_utf8_lossy(&decoded).to_string();
    if content_type.to_ascii_lowercase().starts_with("text/html") {
        strip_html(&text).trim().to_string()
    } else {
        text.trim().to_string()
    }
}

fn split_message(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(index) = find_bytes(raw, b"\r\n\r\n") {
        return (&raw[..index], &raw[index + 4..]);
    }
    if let Some(index) = find_bytes(raw, b"\n\n") {
        return (&raw[..index], &raw[index + 2..]);
    }
    (raw, &[])
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn extract_multipart(content_type: &str, body: &[u8]) -> Vec<u8> {
    let Some(boundary) = header_param(content_type, "boundary") else {
        return body.to_vec();
    };
    let marker = format!("--{boundary}");
    let text = String::from_utf8_lossy(body);
    let mut parts = text.split(&marker);
    parts.next();
    for part in parts {
        let part = part.trim_start_matches(['\r', '\n']);
        if part.starts_with("--") {
            continue;
        }
        let bytes = part.as_bytes();
        let headers = header_map(bytes);
        let part_type = headers
            .get("content-type")
            .map(String::as_str)
            .unwrap_or("text/plain")
            .to_ascii_lowercase();
        let (_, part_body) = split_message(bytes);
        if part_type.starts_with("multipart/") {
            let nested = extract_multipart(&part_type, part_body);
            if !nested.is_empty() {
                return nested;
            }
            continue;
        }
        if part_type.starts_with("text/plain") {
            let encoding = headers
                .get("content-transfer-encoding")
                .map(String::as_str)
                .unwrap_or("");
            return decode_transfer(encoding, part_body);
        }
    }
    Vec::new()
}

fn header_param(header: &str, name: &str) -> Option<String> {
    for segment in header.split(';').skip(1) {
        let Some((key, value)) = segment.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case(name) {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn decode_transfer(encoding: &str, bytes: &[u8]) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => decode_base64(bytes),
        "quoted-printable" => decode_quoted_printable(bytes),
        _ => bytes.to_vec(),
    }
}

fn decode_base64(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => continue,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    out
}

fn decode_quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'=' {
            if bytes.get(index + 1) == Some(&b'\r') && bytes.get(index + 2) == Some(&b'\n') {
                index += 3;
                continue;
            }
            if bytes.get(index + 1) == Some(&b'\n') {
                index += 2;
                continue;
            }
            if let (Some(high), Some(low)) = (
                bytes.get(index + 1).and_then(|value| hex_value(*value)),
                bytes.get(index + 2).and_then(|value| hex_value(*value)),
            ) {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(byte);
        index += 1;
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(character),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn rfc2822_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(days.rem_euclid(7)) as usize];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month_name = months[(month.saturating_sub(1) as usize).min(11)];
    format!("{weekday}, {day:02} {month_name} {year:04} {hour:02}:{minute:02}:{second:02} +0000")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted / 146_097
    } else {
        (shifted - 146_096) / 146_097
    };
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}
