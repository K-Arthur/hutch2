use serde_json::Value;

use crate::work::diff::DiffLine;
use crate::work::receipts::ReceiptView;

pub(super) fn change_path(raw: &Value, receipt: Option<&ReceiptView>, tool_name: &str) -> String {
    for key in ["path", "file", "file_path"] {
        if let Some(value) = raw.get(key).and_then(Value::as_str) {
            return value.to_string();
        }
    }
    if let Some(receipt) = receipt {
        if let Some(target) = &receipt.target {
            return target.clone();
        }
        if let Some(command) = &receipt.command {
            return command.clone();
        }
    }
    if let Some(command) = raw.get("command").and_then(Value::as_str) {
        return command.to_string();
    }
    tool_name.to_string()
}

pub(super) fn change_lines(
    raw: &Value,
    receipt: Option<&ReceiptView>,
    tool_name: &str,
    path: &str,
) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    let mut parsed = parse_raw_lines(raw);
    if parsed.0.is_empty()
        && let Some(receipt) = receipt
    {
        parsed = parse_receipt_lines(receipt);
    }
    let (mut lines, additions, deletions) = parsed;
    if let Some(receipt) = receipt
        && lines.is_empty()
        && let Some(output) = &receipt.output
    {
        let first = output.trim().lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            lines.push(DiffLine::Note(format!(
                "receipt output: {}",
                truncate_text(first, 120)
            )));
        }
    }
    if lines.is_empty() {
        lines.push(DiffLine::Note(format!(
            "{tool_name} {path} recorded; no patch, content or result in the record"
        )));
    }
    (lines, additions, deletions)
}

fn parse_raw_lines(raw: &Value) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    if let Some(patch) = raw
        .get("patch")
        .or_else(|| raw.get("diff"))
        .and_then(Value::as_str)
    {
        return counted_patch(patch);
    }
    if raw.get("old_string").is_some() || raw.get("new_string").is_some() {
        return old_new_lines(raw);
    }
    if let Some(content) = raw.get("content").and_then(Value::as_str) {
        return content_lines(content);
    }
    (Vec::new(), None, None)
}

fn old_new_lines(raw: &Value) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    let old = raw
        .get("old_string")
        .and_then(Value::as_str)
        .map(split_lines)
        .unwrap_or_default();
    let new = raw
        .get("new_string")
        .and_then(Value::as_str)
        .map(split_lines)
        .unwrap_or_default();
    let mut lines: Vec<DiffLine> = old.iter().map(|line| DiffLine::Del(line.clone())).collect();
    lines.extend(new.iter().map(|line| DiffLine::Add(line.clone())));
    (lines, Some(new.len()), Some(old.len()))
}

fn content_lines(content: &str) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    let content_lines = split_lines(content);
    let mut lines = vec![DiffLine::Note(format!(
        "content in the tool record: {} line(s), no before/after diff recorded",
        content_lines.len()
    ))];
    lines.extend(content_lines.into_iter().take(12).map(DiffLine::Context));
    (lines, None, None)
}

fn parse_receipt_lines(receipt: &ReceiptView) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    if let Some(output) = &receipt.output {
        let parsed = parse_patch(output);
        if parsed
            .iter()
            .any(|line| matches!(line, DiffLine::Add(_) | DiffLine::Del(_)))
        {
            return count_lines(parsed);
        }
    }
    if receipt.outcome_word() == "denied" {
        return receipt_note(format!(
            "{} denied · receipt {} · {}",
            receipt.tool_call_id,
            receipt.receipt_id,
            receipt.trace.label()
        ));
    }
    if receipt.kind == "execution" {
        return receipt_note(format!(
            "execution receipt {} · {} · {}",
            receipt.receipt_id,
            receipt.outcome_word(),
            receipt.trace.label()
        ));
    }
    (Vec::new(), None, None)
}

fn receipt_note(text: String) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    (vec![DiffLine::Note(text)], None, None)
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

fn parse_patch(text: &str) -> Vec<DiffLine> {
    text.lines()
        .map(|line| {
            if let Some(rest) = line.strip_prefix('+') {
                DiffLine::Add(rest.to_string())
            } else if let Some(rest) = line.strip_prefix('-') {
                DiffLine::Del(rest.to_string())
            } else {
                DiffLine::Context(line.to_string())
            }
        })
        .collect()
}

fn counted_patch(text: &str) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    count_lines(parse_patch(text))
}

fn count_lines(lines: Vec<DiffLine>) -> (Vec<DiffLine>, Option<usize>, Option<usize>) {
    let adds = lines
        .iter()
        .filter(|line| matches!(line, DiffLine::Add(_)))
        .count();
    let dels = lines
        .iter()
        .filter(|line| matches!(line, DiffLine::Del(_)))
        .count();
    (lines, Some(adds), Some(dels))
}

fn truncate_text(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}
