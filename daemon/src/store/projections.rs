//! Read-side projections for C1 v1.3 RunDetail fields and run origin.

use crate::json::Json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextAccounting {
    pub original_tokens: u64,
    pub layer_one_tokens: u64,
    pub after_tokens: u64,
    pub context_length: u64,
    pub threshold_tokens: u64,
    pub condense_count: u64,
    pub blocked: bool,
}

impl ContextAccounting {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("original_tokens", Json::from(self.original_tokens)),
            ("layer_one_tokens", Json::from(self.layer_one_tokens)),
            ("after_tokens", Json::from(self.after_tokens)),
            ("context_length", Json::from(self.context_length)),
            ("threshold_tokens", Json::from(self.threshold_tokens)),
            ("condense_count", Json::from(self.condense_count)),
            ("blocked", Json::from(self.blocked)),
        ])
    }
}

pub fn context_accounting_json(value: Option<&ContextAccounting>) -> Json {
    value.map(ContextAccounting::to_json).unwrap_or(Json::Null)
}

/// Project `RunDetail.context_accounting` from the run's condense records.
/// Only fired condense records carry measured numbers, so a run with only a
/// blocked record projects nothing instead of inventing zeros.
pub fn context_accounting(records: &[Json], run_id: &str) -> Option<ContextAccounting> {
    let mut latest: Option<ContextAccounting> = None;
    let mut blocked = false;
    for record in records {
        if record.get("run_id").and_then(Json::as_str) != Some(run_id) {
            continue;
        }
        let Some(payload) = condense_payload(record) else {
            continue;
        };
        match payload.get("event").and_then(Json::as_str) {
            Some("context.condense") => {
                let Some(accounting) = fired_accounting(payload) else {
                    continue;
                };
                let count = latest
                    .as_ref()
                    .map(|value| value.condense_count + 1)
                    .unwrap_or(1);
                latest = Some(ContextAccounting {
                    condense_count: count,
                    blocked,
                    ..accounting
                });
            }
            Some("context.condense.blocked") => blocked = true,
            _ => {}
        }
    }
    latest.map(|mut value| {
        value.blocked = blocked;
        value
    })
}

fn condense_payload(record: &Json) -> Option<&Json> {
    if record.get("type").and_then(Json::as_str) == Some("context.condense") {
        return record.get("payload");
    }
    if record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        && record.get("source").and_then(Json::as_str) == Some("hutch:context")
    {
        return record.get("raw");
    }
    None
}

fn fired_accounting(payload: &Json) -> Option<ContextAccounting> {
    let threshold = payload.get("threshold")?;
    Some(ContextAccounting {
        original_tokens: payload.get("original_tokens")?.as_u64()?,
        layer_one_tokens: payload.get("layer_one_tokens")?.as_u64()?,
        after_tokens: payload.get("after_tokens")?.as_u64()?,
        context_length: threshold.get("context_length")?.as_u64()?,
        threshold_tokens: threshold.get("threshold_tokens")?.as_u64()?,
        condense_count: 0,
        blocked: false,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOrigin {
    pub reference: String,
    pub kind: Option<&'static str>,
    pub channel: Option<String>,
    pub job_chat_id: Option<String>,
}

impl RunOrigin {
    pub fn to_json(&self) -> Json {
        let mut entries = vec![("ref", Json::string(&self.reference))];
        if let Some(kind) = self.kind {
            entries.push(("kind", Json::string(kind)));
        }
        entries.push(("channel", Json::from(self.channel.clone())));
        entries.push(("job_chat_id", Json::from(self.job_chat_id.clone())));
        Json::object(entries)
    }
}

/// Project the contracted `RunOrigin` shape onto a run view from the stored
/// `run.started.source.ref` plus the channel message record's job chat id.
pub fn run_origin(records: &[Json], run_id: &str, start: &Json) -> Option<RunOrigin> {
    let reference = start
        .get("source")
        .and_then(|source| source.get("ref"))
        .and_then(Json::as_str)?;
    let channel = !reference.is_empty() && reference.starts_with("channel:");
    let job_chat_id = channel
        .then(|| channel_job_chat_id(records, run_id))
        .flatten();
    run_origin_value(reference, job_chat_id)
}

pub(super) fn run_origin_value(reference: &str, job_chat_id: Option<String>) -> Option<RunOrigin> {
    if reference.is_empty() {
        return None;
    }
    let channel = reference.strip_prefix("channel:").map(str::to_string);
    let job_chat_id = channel.as_ref().and(job_chat_id);
    Some(RunOrigin {
        reference: reference.to_string(),
        kind: origin_kind(reference),
        channel,
        job_chat_id,
    })
}

fn origin_kind(reference: &str) -> Option<&'static str> {
    if reference == "supervisor" {
        Some("supervisor")
    } else if reference == "router" {
        Some("router")
    } else if reference.starts_with("channel:") {
        Some("channel")
    } else if reference.starts_with("schedule:") {
        Some("schedule")
    } else if reference.starts_with("trigger:") {
        Some("trigger")
    } else {
        None
    }
}

pub(super) fn channel_job_chat_id(records: &[Json], run_id: &str) -> Option<String> {
    records
        .iter()
        .filter(|record| record.get("run_id").and_then(Json::as_str) == Some(run_id))
        .find_map(channel_chat_id)
}

pub(super) fn channel_chat_id(record: &Json) -> Option<String> {
    if record.get("type").and_then(Json::as_str) == Some("channel.message") {
        return record
            .get("payload")?
            .get("job_chat_id")?
            .as_str()
            .map(str::to_string);
    }
    if record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        && record.get("source").and_then(Json::as_str) == Some("hutch:channel")
        && record.get("reason").and_then(Json::as_str) == Some("channel message")
    {
        return record
            .get("raw")?
            .get("job_chat_id")?
            .as_str()
            .map(str::to_string);
    }
    None
}
