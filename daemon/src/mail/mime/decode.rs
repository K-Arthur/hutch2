//! Transfer-encoding and HTML-to-text helpers for inbound mail.

use super::super::encoding::base64_decode;

/// Strip tags and decode a small set of HTML entities into readable text.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut state = HtmlState::default();
    let lower = html.to_ascii_lowercase();
    let mut index = 0;
    while index < html.len() {
        let ch = html[index..].chars().next().unwrap_or(' ');
        let width = ch.len_utf8();
        if state.skip {
            if lower[index..].starts_with("</script") || lower[index..].starts_with("</style") {
                state.skip = false;
            }
            index += width;
            continue;
        }
        if !state.in_tag
            && (lower[index..].starts_with("<script") || lower[index..].starts_with("<style"))
        {
            state.skip = true;
        }
        state.step(ch, &mut out);
        index += width;
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct HtmlState {
    in_tag: bool,
    skip: bool,
}

impl HtmlState {
    fn step(&mut self, ch: char, out: &mut String) {
        match ch {
            '<' => self.in_tag = true,
            '>' => {
                self.in_tag = false;
                out.push(' ');
            }
            _ if !self.in_tag => out.push(ch),
            _ => {}
        }
    }
}

pub fn decode_transfer(encoding: &str, bytes: &[u8]) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => {
            base64_decode(&String::from_utf8_lossy(bytes)).unwrap_or_else(|_| bytes.to_vec())
        }
        "quoted-printable" => decode_quoted_printable(bytes),
        _ => bytes.to_vec(),
    }
}

fn decode_quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'='
            && let Some((next, byte)) = soft_or_hex(bytes, index)
        {
            if let Some(byte) = byte {
                out.push(byte);
            }
            index = next;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// Returns the next index and, unless this is a soft line break, the byte.
fn soft_or_hex(bytes: &[u8], index: usize) -> Option<(usize, Option<u8>)> {
    if bytes.get(index + 1) == Some(&b'\r') && bytes.get(index + 2) == Some(&b'\n') {
        return Some((index + 3, None));
    }
    if bytes.get(index + 1) == Some(&b'\n') {
        return Some((index + 2, None));
    }
    let high = hex(*bytes.get(index + 1)?)?;
    let low = hex(*bytes.get(index + 2)?)?;
    Some((index + 3, Some((high << 4) | low)))
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn truncate_text(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}
