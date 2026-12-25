//! Zero-dependency XML escaping and rational frame-time helpers for NLE export.

use crate::probe::parse_rational;

pub(super) fn escape_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') => {}
            other => out.push(other),
        }
    }
    out
}

pub(super) fn escape_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ if ch.is_control() => {}
            other => out.push(other),
        }
    }
    out
}

pub(super) fn parse_fps_rational(fps: &str) -> (u64, u64) {
    let trimmed = fps.trim();
    if let Some((num_s, den_s)) = trimmed.split_once('/')
        && let (Ok(num), Ok(den)) = (num_s.trim().parse::<u64>(), den_s.trim().parse::<u64>())
        && num > 0
        && den > 0
    {
        return (num, den);
    }
    if let Some(rate) = parse_rational(trimmed)
        && rate > 0.0
    {
        let num = (rate * 1000.0).round() as u64;
        return (num.max(1), 1000);
    }
    (30, 1)
}

pub(super) fn us_to_frames(us: u64, fps_num: u64, fps_den: u64) -> u64 {
    let num = (us as u128) * (fps_num as u128);
    let den = 1_000_000u128 * (fps_den as u128);
    ((num + den / 2) / den) as u64
}

pub(super) fn us_to_fcpxml_time(us: u64, fps_num: u64, fps_den: u64) -> String {
    if us == 0 {
        return "0s".to_string();
    }
    let frames = us_to_frames(us, fps_num, fps_den);
    let num = frames * fps_den;
    format!("{num}/{fps_num}s")
}

pub(super) fn format_timestamp_hms(us: u64) -> String {
    let total_secs = us / 1_000_000;
    let hours = total_secs / 3600;
    let mins = (total_secs / 60) % 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

pub(super) fn format_timestamp_ms(us: u64) -> String {
    let total_ms = us / 1_000;
    let ms = total_ms % 1_000;
    let total_secs = total_ms / 1_000;
    let mins = (total_secs / 60) % 60;
    let secs = total_secs % 60;
    let hours = total_secs / 3600;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}.{ms:03}")
    } else {
        format!("{mins:02}:{secs:02}.{ms:03}")
    }
}

pub(super) fn file_url(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut out = String::from("file://");
    if !normalized.starts_with('/') {
        out.push('/');
    }
    for byte in normalized.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' | b'~' | b':' => {
                out.push(byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}
