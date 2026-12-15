use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::settings_export::{read_optional, write_file};

pub(crate) fn export_transcripts(
    app_data: &Path,
    root: &Path,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let source = app_data.join("transcript").join("events.jsonl");
    let raw = read_optional(&source)?;
    if let Some(text) = raw.as_deref() {
        write_file(root, "transcripts/events.jsonl", text, files)?;
    }
    let (summary, _) = match raw.as_deref() {
        Some(text) => summarize_runs(text),
        None => (
            "# Transcripts\n\nNo transcript records exist in the store yet.\n".to_string(),
            0,
        ),
    };
    write_file(root, "transcripts/runs.md", &summary, files)
}

fn summarize_runs(raw: &str) -> (String, usize) {
    let mut runs: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut unparsed = Vec::new();
    let mut count = 0usize;
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(record) => {
                let run_id = record
                    .get("run_id")
                    .and_then(Value::as_str)
                    .unwrap_or("store")
                    .to_string();
                runs.entry(run_id).or_default().push(record);
                count += 1;
            }
            Err(error) => unparsed.push(format!(
                "- Unparsed record at line {} (raw line stays in events.jsonl): {error}",
                index + 1
            )),
        }
    }
    let mut out = format!(
        "# Transcripts\n\nExported from the Hutch transcript store. Records: {count}. The raw JSON Lines copy is transcripts/events.jsonl.\n"
    );
    for line in &unparsed {
        out.push_str(line);
        out.push('\n');
    }
    for (run_id, mut records) in runs {
        records.sort_by_key(|record| record.get("store_seq").and_then(Value::as_u64).unwrap_or(0));
        out.push_str(&format!("\n## {}\n\n", run_heading(&run_id)));
        for record in &records {
            out.push_str(&summary_line(record));
            out.push('\n');
        }
    }
    (out, count)
}

fn run_heading(run_id: &str) -> String {
    if run_id == "store" {
        "Store-scoped records".to_string()
    } else {
        format!("Run {run_id}")
    }
}

fn summary_line(record: &Value) -> String {
    let at = record
        .get("occurred_at")
        .and_then(Value::as_str)
        .unwrap_or("");
    let kind = record
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("record");
    let seq = record.get("store_seq").and_then(Value::as_u64).unwrap_or(0);
    let payload = record.get("payload").unwrap_or(&Value::Null);
    let detail = event_detail(kind, payload);
    if detail.is_empty() {
        format!("- #{seq} {at} · {kind}")
    } else {
        format!("- #{seq} {at} · {kind} · {detail}")
    }
}

fn event_detail(kind: &str, payload: &Value) -> String {
    match kind {
        "run.started" => {
            let prompt = string_field(payload, "prompt");
            let bot = string_field(payload, "bot_id");
            let model = string_field(payload, "model");
            join_fields(&[
                ("bot", &bot),
                ("model", &model),
                ("prompt", &short(&prompt, 160)),
            ])
        }
        "run.ended" => join_fields(&[
            ("state", &string_field(payload, "state")),
            ("stop_reason", &string_field(payload, "stop_reason")),
            ("content", &short(&string_field(payload, "content"), 200)),
        ]),
        "approval.requested" => join_fields(&[
            ("approval", &string_field(payload, "approval_id")),
            ("action", &action_text(payload)),
            ("target", &target_text(payload)),
            ("policy_reason", &string_field(payload, "policy_reason")),
            ("decision_id", &string_field(payload, "decision_id")),
        ]),
        "approval.decided" => join_fields(&[
            ("approval", &string_field(payload, "approval_id")),
            ("decision", &string_field(payload, "decision")),
        ]),
        "policy.decision" => policy_detail(payload),
        "budget.tick" => cost_detail(payload),
        "tool.proposed" | "tool.executed" => join_fields(&[
            ("tool", &string_field(payload, "tool_name")),
            ("status", &string_field(payload, "status")),
        ]),
        _ => short(&payload.to_string(), 240),
    }
}

fn policy_detail(payload: &Value) -> String {
    let decision = payload.get("decision").unwrap_or(payload);
    join_fields(&[
        ("decision", &string_field(decision, "decision")),
        ("reason", &string_field(decision, "reason_code")),
        ("decision_id", &string_field(decision, "decision_id")),
        (
            "explanation",
            &short(&string_field(decision, "explanation"), 140),
        ),
    ])
}

fn cost_detail(payload: &Value) -> String {
    let cost = payload.get("cost").unwrap_or(&Value::Null);
    let computed = cost
        .get("computed_usd")
        .and_then(Value::as_f64)
        .map(|value| format!("${value:.8}"))
        .unwrap_or_else(|| "unknown".to_string());
    let tokens = format!(
        "priced={} unpriced={}",
        cost.get("priced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cost.get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0)
    );
    format!("computed={computed} {tokens}")
}

fn action_text(payload: &Value) -> String {
    let class = payload
        .pointer("/action/class")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tool = payload
        .pointer("/action/tool")
        .and_then(Value::as_str)
        .unwrap_or("");
    if class.is_empty() {
        tool.to_string()
    } else {
        format!("{class}/{tool}")
    }
}

fn target_text(payload: &Value) -> String {
    let kind = payload
        .pointer("/target/kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let value = payload
        .pointer("/target/value")
        .and_then(Value::as_str)
        .unwrap_or("");
    if kind.is_empty() {
        value.to_string()
    } else {
        format!("{kind}:{value}")
    }
}

fn join_fields(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn short(text: &str, limit: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    if cleaned.chars().count() <= limit {
        cleaned
    } else {
        let tail: String = cleaned.chars().take(limit).collect();
        format!("{tail}…")
    }
}
