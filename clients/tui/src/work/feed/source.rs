use std::collections::BTreeSet;

use serde_json::Value;

use crate::work::routines::find_record;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BriefSource {
    pub kind: String,
    pub id: String,
    pub run_id: Option<String>,
    pub store_seq: Option<u64>,
    pub watcher_id: Option<String>,
    pub path: Option<String>,
    pub change: Option<String>,
    pub diff_id: Option<String>,
    pub observed_at: Option<String>,
    pub digest_id: Option<String>,
    pub run_records: Vec<u64>,
    pub action_class: Option<String>,
    pub action_tool: Option<String>,
    pub target_kind: Option<String>,
    pub target_value: Option<String>,
    pub summary: Option<String>,
    pub requested_at: Option<String>,
    pub expires_at: Option<String>,
    pub policy_reason: Option<String>,
    pub rule_ids: Vec<String>,
    pub records: Vec<u64>,
    pub window_start: Option<String>,
    pub window_end: Option<String>,
    pub href: Option<String>,
}

impl BriefSource {
    pub fn from_value(value: &Value) -> Self {
        Self {
            kind: text(value, "kind"),
            id: text(value, "id"),
            run_id: nonempty(value, "run_id"),
            store_seq: value.get("store_seq").and_then(Value::as_u64),
            watcher_id: nonempty(value, "watcher_id"),
            path: nonempty(value, "path"),
            change: nonempty(value, "change"),
            diff_id: nonempty(value, "diff_id"),
            observed_at: nonempty(value, "observed_at"),
            digest_id: nonempty(value, "digest_id"),
            run_records: u64_list(value.get("run_records")),
            action_class: nonempty(value, "action_class"),
            action_tool: nonempty(value, "action_tool"),
            target_kind: nonempty(value, "target_kind"),
            target_value: nonempty(value, "target_value"),
            summary: nonempty(value, "summary"),
            requested_at: nonempty(value, "requested_at"),
            expires_at: nonempty(value, "expires_at"),
            policy_reason: nonempty(value, "policy_reason"),
            rule_ids: string_list(value.get("rule_ids")),
            records: u64_list(value.get("records")),
            window_start: nonempty(value, "window_start"),
            window_end: nonempty(value, "window_end"),
            href: nonempty(value, "href"),
        }
    }

    pub fn source_run_id(&self) -> Option<&str> {
        self.run_id
            .as_deref()
            .or_else(|| (self.kind == "run").then_some(self.id.as_str()))
    }

    pub fn watcher_kind(&self) -> bool {
        matches!(self.kind.as_str(), "folder" | "mail" | "calendar")
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("kind: {}", self.kind)];
        if !self.id.trim().is_empty() {
            lines.push(format!("id: {}", self.id));
        }
        if let Some(run_id) = &self.run_id {
            lines.push(format!("run id: {run_id}"));
        }
        if let Some(seq) = self.store_seq {
            lines.push(format!("store_seq: {seq}"));
        }
        let mut push = |label: &str, value: &str| {
            if !value.trim().is_empty() {
                lines.push(format!("{label}: {value}"));
            }
        };
        self.kind_lines(&mut push);
        lines
    }

    fn kind_lines(&self, push: &mut impl FnMut(&str, &str)) {
        if let Some(watcher) = &self.watcher_id {
            push("watcher", watcher);
        }
        if let Some(path) = &self.path {
            push("path", path);
        }
        if let Some(change) = &self.change {
            push("change", change);
        }
        if let Some(diff) = &self.diff_id {
            push("diff", diff);
        }
        if let Some(observed) = &self.observed_at {
            push("observed", observed);
        }
        if let Some(digest) = &self.digest_id {
            push("digest", digest);
        }
        if !self.run_records.is_empty() {
            push("run records", &join_u64(&self.run_records));
        }
        self.approval_lines(push);
        self.audit_lines(push);
    }

    fn approval_lines(&self, push: &mut impl FnMut(&str, &str)) {
        let action = match (&self.action_class, &self.action_tool) {
            (Some(class), Some(tool)) => format!("{class} · {tool}"),
            (Some(class), None) => class.clone(),
            (None, Some(tool)) => tool.clone(),
            (None, None) => String::new(),
        };
        push("action", &action);
        let target = match (&self.target_kind, &self.target_value) {
            (Some(kind), Some(value)) => format!("{kind} {value}"),
            (_, Some(value)) => value.clone(),
            _ => String::new(),
        };
        push("target", &target);
        push("summary", self.summary.as_deref().unwrap_or(""));
        push("requested", self.requested_at.as_deref().unwrap_or(""));
        push("expires", self.expires_at.as_deref().unwrap_or(""));
        push("policy reason", self.policy_reason.as_deref().unwrap_or(""));
    }

    fn audit_lines(&self, push: &mut impl FnMut(&str, &str)) {
        if !self.rule_ids.is_empty() {
            push("rules", &self.rule_ids.join(", "));
        }
        if !self.records.is_empty() {
            push("records", &join_u64(&self.records));
        }
        if let Some(start) = &self.window_start {
            let end = self.window_end.as_deref().unwrap_or("");
            push("window", &format!("{start} .. {end}"));
        }
    }
}

pub fn resolve_source_lines(records: &[Value], source: &BriefSource) -> Vec<String> {
    let mut seqs: Vec<u64> = Vec::new();
    if let Some(seq) = source.store_seq {
        seqs.push(seq);
    }
    for seq in &source.records {
        if !seqs.contains(seq) {
            seqs.push(*seq);
        }
    }
    for seq in &source.run_records {
        if !seqs.contains(seq) {
            seqs.push(*seq);
        }
    }
    if seqs.is_empty() {
        return vec!["no transcript record reference on this source".to_string()];
    }
    let mut lines = Vec::new();
    for seq in seqs {
        match find_record(records, seq) {
            Some(record) => {
                lines.push(format!("store record #{seq}"));
                lines.push(record_line(record));
            }
            None => lines.push(format!(
                "store record #{seq} is not present in the transcript store"
            )),
        }
    }
    lines
}

fn record_line(record: &Value) -> String {
    let kind = text(record, "record_kind");
    let record_type = text(record, "type");
    let source = text(record, "source");
    let reason = text(record, "reason");
    let payload = record
        .get("raw")
        .or_else(|| record.get("payload"))
        .cloned()
        .unwrap_or(Value::Null);
    let body = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    if kind == "unmapped" {
        format!("unmapped · source {source} · reason {reason} · raw {body}")
    } else {
        format!("type {record_type} · source {source} · payload {body}")
    }
}

#[derive(Clone, Debug)]
pub struct NextLook {
    pub expression: String,
    pub timezone: String,
    pub configured: bool,
    pub next_label: String,
    pub error: Option<String>,
}

pub fn next_look(app_data: &std::path::Path, now_epoch: i64) -> NextLook {
    let path = app_data.join("scheduler").join("brief.json");
    let (expression, timezone, configured) = match std::fs::read_to_string(&path) {
        Ok(text) => match parse_schedule_file(&text) {
            Ok((expression, timezone)) => (expression, timezone, true),
            Err(error) => {
                return NextLook {
                    expression: String::new(),
                    timezone: String::new(),
                    configured: true,
                    next_label: String::new(),
                    error: Some(format!("invalid {}: {error}", path.display())),
                };
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
            "0 7 * * *".to_string(),
            "America/Vancouver".to_string(),
            false,
        ),
        Err(error) => {
            return NextLook {
                expression: "0 7 * * *".to_string(),
                timezone: "America/Vancouver".to_string(),
                configured: true,
                next_label: String::new(),
                error: Some(format!("cannot read {}: {error}", path.display())),
            };
        }
    };
    compute_next(expression, timezone, configured, now_epoch)
}

fn compute_next(
    expression: String,
    timezone: String,
    configured: bool,
    now_epoch: i64,
) -> NextLook {
    let cron = match crate::work::schedule::Cron::parse(&expression) {
        Ok(cron) => cron,
        Err(error) => {
            return NextLook {
                expression,
                timezone,
                configured,
                next_label: String::new(),
                error: Some(format!("brief schedule: {error}")),
            };
        }
    };
    let zone = match crate::work::schedule::Timezone::load(&timezone) {
        Ok(zone) => zone,
        Err(error) => {
            return NextLook {
                expression,
                timezone,
                configured,
                next_label: String::new(),
                error: Some(error),
            };
        }
    };
    let (next_label, error) = match cron.next_after(&zone, now_epoch) {
        Ok(Some(next)) => (
            format!(
                "{} · {} {timezone}",
                crate::work::schedule::format_utc(next),
                zone.local_string(next)
            ),
            None,
        ),
        Ok(None) => ("no upcoming look".to_string(), None),
        Err(error) => (String::new(), Some(error)),
    };
    NextLook {
        expression,
        timezone,
        configured,
        next_label,
        error,
    }
}

fn parse_schedule_file(text: &str) -> Result<(String, String), String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("JSON error: {error}"))?;
    let expression = text_field(&value, "expression");
    let timezone = text_field(&value, "timezone");
    if expression.trim().is_empty() || timezone.trim().is_empty() {
        return Err("expression and timezone are required".to_string());
    }
    Ok((expression, timezone))
}

fn text(value: &Value, key: &str) -> String {
    text_field(value, key)
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn nonempty(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn u64_list(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn join_u64(values: &[u64]) -> String {
    values
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn priority_refs(priorities: &[crate::work::feed::BriefLine]) -> BTreeSet<String> {
    priorities
        .iter()
        .filter_map(|line| line.reference.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_resolution_finds_store_records_and_reports_gaps() {
        let records = vec![json!({
            "store_seq": 11,
            "record_kind": "unmapped",
            "source": "hutch:watcher",
            "reason": "watch diff",
            "raw": {"source_id": "watched-docs", "diff_id": "diff-1"}
        })];
        let source = BriefSource::from_value(&json!({
            "kind": "folder",
            "id": "fresh.txt",
            "watcher_id": "watched-docs",
            "path": "/tmp/watched/fresh.txt",
            "change": "added",
            "diff_id": "diff-1",
            "store_seq": 11,
            "observed_at": "2026-12-16T05:05:00Z"
        }));
        assert!(source.watcher_kind());
        let lines = resolve_source_lines(&records, &source);
        assert!(lines[0].contains("#11"));
        assert!(lines[1].contains("hutch:watcher"));
        assert!(lines[1].contains("watch diff"));
        let missing = BriefSource::from_value(&json!({"kind": "folder", "store_seq": 99}));
        let lines = resolve_source_lines(&records, &missing);
        assert!(lines[0].contains("not present"));
    }
}
