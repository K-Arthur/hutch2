use serde_json::Value;

use crate::model::RunDetail;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraceRef {
    pub kind: String,
    pub run_seq: Option<u64>,
    pub store_seq: Option<u64>,
    pub source: String,
}

impl TraceRef {
    pub fn from_event(event: &Value) -> Self {
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .or_else(|| event.get("record_kind").and_then(Value::as_str))
            .unwrap_or("record")
            .to_string();
        let source = event
            .get("source")
            .and_then(|source| {
                source
                    .get("ref")
                    .and_then(Value::as_str)
                    .or_else(|| source.as_str())
            })
            .unwrap_or("")
            .to_string();
        Self {
            kind,
            run_seq: event.get("run_seq").and_then(Value::as_u64),
            store_seq: event.get("store_seq").and_then(Value::as_u64),
            source,
        }
    }

    pub fn label(&self) -> String {
        let mut parts = vec![self.kind.clone()];
        if let Some(seq) = self.run_seq {
            parts.push(format!("run seq {seq}"));
        }
        if let Some(seq) = self.store_seq {
            parts.push(format!("store #{seq}"));
        }
        if !self.source.is_empty() && self.source != self.kind {
            parts.push(self.source.clone());
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReceiptView {
    pub receipt_id: String,
    pub kind: String,
    pub outcome: String,
    pub source_form: String,
    pub approval_id: Option<String>,
    pub tool_call_id: String,
    pub command: Option<String>,
    pub target: Option<String>,
    pub output: Option<String>,
    pub output_truncated: bool,
    pub recorded_at: String,
    pub event_type: String,
    pub trace: TraceRef,
}

impl ReceiptView {
    pub fn from_event(event: &Value) -> Option<Self> {
        let event_type = event.get("type").and_then(Value::as_str)?;
        if !matches!(event_type, "tool.executed" | "receipt.stored") {
            return None;
        }
        let receipt = event
            .get("payload")
            .and_then(|payload| payload.get("receipt"))?;
        let text = |key: &str| receipt.get(key).and_then(Value::as_str).map(str::to_string);
        Some(Self {
            receipt_id: text("receipt_id").unwrap_or_default(),
            kind: text("kind").unwrap_or_default(),
            outcome: text("outcome").unwrap_or_default(),
            source_form: text("source_form").unwrap_or_default(),
            approval_id: text("approval_id"),
            tool_call_id: text("tool_call_id").unwrap_or_default(),
            command: text("command"),
            target: text("target"),
            output: text("output"),
            output_truncated: receipt
                .get("output_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            recorded_at: text("recorded_at").unwrap_or_default(),
            event_type: event_type.to_string(),
            trace: TraceRef::from_event(event),
        })
    }

    pub fn outcome_word(&self) -> &str {
        if self.kind == "denial" {
            return "denied";
        }
        match self.outcome.as_str() {
            "executed" => "executed",
            "failed" => "failed",
            "denied" => "denied",
            "" => "unknown",
            other => other,
        }
    }

    pub fn action_summary(&self) -> String {
        if let Some(command) = &self.command {
            return command.clone();
        }
        if let Some(target) = &self.target {
            return target.clone();
        }
        if let Some(output) = &self.output {
            let trimmed = output.trim();
            if !trimmed.is_empty() {
                return trimmed.lines().next().unwrap_or("").to_string();
            }
        }
        self.tool_call_id.clone()
    }

    pub fn output_text(&self) -> String {
        let Some(output) = &self.output else {
            return String::new();
        };
        let trimmed = output.trim().replace('\n', " ");
        if self.output_truncated {
            format!("{trimmed} (truncated in record)")
        } else {
            trimmed
        }
    }
}

pub fn receipts_in(detail: &RunDetail) -> Vec<ReceiptView> {
    detail
        .events
        .iter()
        .filter_map(ReceiptView::from_event)
        .collect()
}

pub fn event_by_store_seq(detail: &RunDetail, store_seq: Option<u64>) -> Option<&Value> {
    let seq = store_seq?;
    detail
        .events
        .iter()
        .chain(detail.unmapped.iter())
        .find(|event| event.get("store_seq").and_then(Value::as_u64) == Some(seq))
}

pub fn find_event<'a>(detail: &'a RunDetail, kind: &str, run_seq: u64) -> Option<&'a Value> {
    detail.events.iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some(kind)
            && event.get("run_seq").and_then(Value::as_u64) == Some(run_seq)
    })
}
