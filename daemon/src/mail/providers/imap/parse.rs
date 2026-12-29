//! IMAP LIST and literal response parsing helpers.

use super::super::super::types::Folder;
use super::{ImapConfig, imap_command};

pub fn protocol_error(output: &[u8]) -> Option<String> {
    let mut index = 0usize;
    while index < output.len() {
        let end = line_end(output, index);
        let text = String::from_utf8_lossy(&output[index..end]);
        let trimmed = text.trim_start();
        if error_status_line(trimmed) {
            return Some(trimmed.chars().take(160).collect());
        }
        let mut next = skip_newline(output, end);
        if let Some(size) = literal_size(&output[index..end]) {
            next = next.saturating_add(size);
        }
        index = next.max(index + 1);
    }
    None
}

fn line_end(output: &[u8], start: usize) -> usize {
    output[start..]
        .iter()
        .position(|byte| *byte == b'\r' || *byte == b'\n')
        .map(|offset| start + offset)
        .unwrap_or(output.len())
}

fn skip_newline(output: &[u8], mut index: usize) -> usize {
    if output.get(index) == Some(&b'\r') {
        index += 1;
    }
    if output.get(index) == Some(&b'\n') {
        index += 1;
    }
    index
}

fn literal_size(line: &[u8]) -> Option<usize> {
    let end = line.len();
    if line.get(end.checked_sub(1)?) != Some(&b'}') {
        return None;
    }
    let open = line[..end - 1].iter().rposition(|byte| *byte == b'{')?;
    let preceded = open == 0 || matches!(line[open - 1], b' ' | b'(' | b'[');
    if !preceded {
        return None;
    }
    let digits = std::str::from_utf8(&line[open + 1..end - 1]).ok()?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn error_status_line(line: &str) -> bool {
    let mut tokens = line.split_whitespace();
    let first = tokens.next().unwrap_or("");
    let second = tokens.next().unwrap_or("");
    !first.is_empty() && matches!(second, "NO" | "BAD")
}

pub fn extract_literal(output: &[u8]) -> Option<Vec<u8>> {
    let mut index = 0;
    while index < output.len() {
        if output[index] != b'{' {
            index += 1;
            continue;
        }
        let mut cursor = index + 1;
        while cursor < output.len() && output[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if cursor == index + 1 || output.get(cursor) != Some(&b'}') {
            index += 1;
            continue;
        }
        let Ok(size) = std::str::from_utf8(&output[index + 1..cursor])
            .unwrap_or("")
            .parse::<usize>()
        else {
            index = cursor + 1;
            continue;
        };
        cursor += 1;
        if output.get(cursor) == Some(&b'\r') {
            cursor += 1;
        }
        if output.get(cursor) == Some(&b'\n') {
            cursor += 1;
        }
        if let Some(end) = cursor.checked_add(size)
            && end <= output.len()
        {
            return Some(output[cursor..end].to_vec());
        }
        index = cursor.max(index + 1);
    }
    None
}

pub fn listed_folders(config: &ImapConfig) -> crate::mail::types::MailResult<Vec<Folder>> {
    let output = imap_command(config, "INBOX", "LIST \"\" \"*\"")
        .map_err(|error| super::ops::map_imap_error(error, "IMAP"))?;
    Ok(parse_list(&output))
}

fn parse_list(output: &[u8]) -> Vec<Folder> {
    let text = String::from_utf8_lossy(output);
    let mut folders = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("* LIST") else {
            continue;
        };
        let Some(folder) = parse_list_line(rest) else {
            continue;
        };
        if !folders.iter().any(|item: &Folder| item.name == folder.name) {
            folders.push(folder);
        }
    }
    folders
}

fn parse_list_line(rest: &str) -> Option<Folder> {
    let rest = rest.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let close = rest.find(')')?;
    let flags = rest[1..close].to_ascii_lowercase();
    let after_flags = rest[close + 1..].trim_start();
    let (_delimiter, after_delimiter) = read_token(after_flags)?;
    let (name, _left) = read_token(after_delimiter.trim_start())?;
    if name.is_empty() {
        return None;
    }
    let lowered = name.to_ascii_lowercase();
    let role = if flags.contains("\\archive") || lowered == "archive" {
        Some("archive".to_string())
    } else if flags.contains("\\sent") || lowered == "sent" || lowered == "sent items" {
        Some("sent".to_string())
    } else if flags.contains("\\drafts") || lowered == "drafts" {
        Some("drafts".to_string())
    } else if flags.contains("\\trash") || lowered == "trash" {
        Some("trash".to_string())
    } else if lowered == "inbox" {
        Some("inbox".to_string())
    } else {
        None
    };
    Some(Folder {
        id: name.clone(),
        name,
        role,
    })
}

fn read_token(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    if let Some(quoted) = text.strip_prefix('"') {
        let mut value = String::new();
        let mut escaped = false;
        for (index, ch) in quoted.char_indices() {
            if escaped {
                value.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                return Some((value, &quoted[index + 1..]));
            } else {
                value.push(ch);
            }
        }
        return None;
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    Some((text[..end].to_string(), &text[end..]))
}

#[cfg(test)]
pub(super) fn parse_list_for_test(output: &[u8]) -> Vec<Folder> {
    parse_list(output)
}
