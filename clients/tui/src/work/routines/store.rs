use std::fs;
use std::path::Path;

use serde_json::Value;

pub fn load_store_records(app_data: &Path) -> Result<Vec<Value>, String> {
    if app_data.as_os_str().is_empty() {
        return Ok(Vec::new());
    }
    let path = app_data.join("transcript").join("events.jsonl");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let mut records = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(trimmed).map_err(|error| {
            format!(
                "invalid JSON in {} line {}: {error}",
                path.display(),
                index + 1
            )
        })?;
        records.push(value);
    }
    Ok(records)
}

pub fn find_record(records: &[Value], store_seq: u64) -> Option<&Value> {
    records.iter().find(|record| {
        record
            .get("store_seq")
            .and_then(Value::as_u64)
            .is_some_and(|seq| seq == store_seq)
    })
}

pub fn scheduler_records(records: &[Value]) -> Vec<&Value> {
    let mut found: Vec<&Value> = records
        .iter()
        .filter(|record| {
            str_at(record, "record_kind") == Some("unmapped")
                && str_at(record, "source") == Some("hutch:scheduler")
        })
        .collect();
    found.sort_by_key(|record| record.get("store_seq").and_then(Value::as_u64).unwrap_or(0));
    found
}

pub fn raw(record: &Value) -> Option<&Value> {
    record.get("raw").filter(|value| value.is_object())
}

pub fn reason(record: &Value) -> &str {
    str_at(record, "reason").unwrap_or("")
}

pub fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_store_records_and_reports_malformed_lines() {
        let base = std::env::temp_dir().join(format!("hutch-tui-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_store_records(&base), Ok(Vec::new()));
        let dir = base.join("transcript");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join("events.jsonl"),
            "{\"store_seq\":1,\"record_kind\":\"unmapped\",\"source\":\"hutch:scheduler\",\"reason\":\"schedule armed\",\"raw\":{\"bot_id\":\"alpha\"}}\n\n",
        )
        .expect("write");
        let records = load_store_records(&base).expect("records");
        assert_eq!(records.len(), 1);
        assert_eq!(
            find_record(&records, 1)
                .and_then(raw)
                .and_then(|v| str_at(v, "bot_id")),
            Some("alpha")
        );
        assert_eq!(scheduler_records(&records).len(), 1);
        fs::write(dir.join("events.jsonl"), "not json\n").expect("write");
        let error = load_store_records(&base).expect_err("error");
        assert!(error.contains("line 1"));
        let _ = fs::remove_dir_all(&base);
    }
}
