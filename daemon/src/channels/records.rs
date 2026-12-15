use std::collections::HashSet;

use crate::json::Json;
use crate::store::Store;

#[derive(Clone, Debug)]
pub struct ChannelTarget {
    pub chat_id: String,
    pub message_id: String,
    pub subject: Option<String>,
    pub references: Vec<String>,
}

impl ChannelTarget {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("chat_id", Json::string(&self.chat_id)),
            ("message_id", Json::string(&self.message_id)),
            ("subject", Json::from(self.subject.clone())),
            (
                "references",
                Json::Array(self.references.iter().map(Json::from).collect()),
            ),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let chat_id = value.get("chat_id")?.as_str()?.to_string();
        let message_id = value
            .get("message_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let subject = value
            .get("subject")
            .and_then(Json::as_str)
            .map(str::to_string);
        let references = value
            .get("references")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            chat_id,
            message_id,
            subject,
            references,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ChannelJob {
    pub job_chat_id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct ChannelRun {
    pub run_id: String,
    pub channel: String,
    pub conversation_key: String,
    pub job_chat_id: String,
    pub title: String,
    pub message: String,
    pub target: Option<ChannelTarget>,
}

#[derive(Clone, Debug)]
pub struct PendingApproval {
    pub run_id: String,
    pub approval_id: String,
    pub summary: String,
}

pub fn read_records(store: &Store) -> Result<Vec<Json>, String> {
    store.records().map_err(|error| error.to_string())
}

pub fn channel_messages(records: &[Json]) -> Vec<ChannelRun> {
    records
        .iter()
        .filter_map(channel_message)
        .collect::<Vec<_>>()
}

fn channel_message(record: &Json) -> Option<ChannelRun> {
    if record.get("record_kind").and_then(Json::as_str) != Some("unmapped") {
        return None;
    }
    if record.get("source").and_then(Json::as_str) != Some("hutch:channel") {
        return None;
    }
    if record.get("reason").and_then(Json::as_str) != Some("channel message") {
        return None;
    }
    let raw = record.get("raw")?;
    let target = raw.get("target").and_then(ChannelTarget::from_json);
    Some(ChannelRun {
        run_id: record
            .get("run_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        channel: raw
            .get("channel")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        conversation_key: raw
            .get("conversation_key")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        job_chat_id: raw
            .get("job_chat_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        title: raw
            .get("title")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        message: raw
            .get("message")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        target,
    })
}

pub fn find_job(records: &[Json], conversation_key: &str) -> Option<ChannelJob> {
    channel_messages(records)
        .into_iter()
        .rev()
        .find(|item| item.conversation_key == conversation_key && !item.job_chat_id.is_empty())
        .map(|item| ChannelJob {
            job_chat_id: item.job_chat_id,
            title: item.title,
        })
}

pub fn next_job_id(records: &[Json]) -> String {
    let existing: HashSet<String> = channel_messages(records)
        .into_iter()
        .map(|item| item.job_chat_id)
        .collect();
    let mut index = existing.len() + 1;
    loop {
        let candidate = format!("job-channel-{index}");
        if !existing.contains(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

pub fn job_runs(records: &[Json], job_chat_id: &str) -> Vec<ChannelRun> {
    channel_messages(records)
        .into_iter()
        .filter(|item| item.job_chat_id == job_chat_id)
        .collect()
}

pub fn job_target(records: &[Json], job_chat_id: &str) -> Option<ChannelTarget> {
    job_runs(records, job_chat_id)
        .into_iter()
        .rev()
        .find_map(|item| item.target)
}

pub fn prior_turns(records: &[Json], job_chat_id: &str) -> Vec<(String, Option<String>)> {
    job_runs(records, job_chat_id)
        .into_iter()
        .map(|item| {
            let assistant = run_ended_content(records, &item.run_id);
            (item.message, assistant)
        })
        .collect()
}

pub fn run_ended_content(records: &[Json], run_id: &str) -> Option<String> {
    records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some("run.ended")
        })
        .and_then(|record| record.get("payload"))
        .and_then(|payload| payload.get("content"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub fn pending_approvals(records: &[Json], job_chat_id: &str) -> Vec<PendingApproval> {
    let run_ids: HashSet<String> = job_runs(records, job_chat_id)
        .into_iter()
        .map(|item| item.run_id)
        .collect();
    let mut ended = HashSet::new();
    let mut settled = HashSet::new();
    let mut requested = Vec::new();
    for record in records {
        let run_id = record.get("run_id").and_then(Json::as_str).unwrap_or("");
        match record.get("type").and_then(Json::as_str) {
            Some("run.ended") => {
                ended.insert(run_id.to_string());
            }
            Some("approval.requested") => {
                if !run_ids.contains(run_id) {
                    continue;
                }
                if let Some(payload) = record.get("payload") {
                    let approval_id = payload
                        .get("approval_id")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string();
                    let summary = payload
                        .get("summary")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string();
                    requested.push(PendingApproval {
                        run_id: run_id.to_string(),
                        approval_id,
                        summary,
                    });
                }
            }
            Some("approval.decided") | Some("approval.expired") | Some("approval.withdrawn") => {
                if let Some(approval_id) = record
                    .get("payload")
                    .and_then(|payload| payload.get("approval_id"))
                    .and_then(Json::as_str)
                {
                    settled.insert(approval_id.to_string());
                }
            }
            _ => {}
        }
    }
    requested
        .into_iter()
        .filter(|approval| {
            !approval.approval_id.is_empty()
                && !settled.contains(&approval.approval_id)
                && !ended.contains(&approval.run_id)
        })
        .collect()
}

pub fn has_marker(records: &[Json], run_id: &str, reason: &str, key: &str, value: &str) -> bool {
    records.iter().any(|record| {
        record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
            && record.get("source").and_then(Json::as_str) == Some("hutch:channel")
            && record.get("reason").and_then(Json::as_str) == Some(reason)
            && record.get("run_id").and_then(Json::as_str) == Some(run_id)
            && record
                .get("raw")
                .and_then(|raw| raw.get(key))
                .and_then(Json::as_str)
                == Some(value)
    })
}

pub fn record_unpaired(
    store: &Store,
    channel: &str,
    sender: &str,
    message_id: &str,
    detail: &str,
) -> Result<(), String> {
    let raw = Json::object(vec![
        ("channel", Json::string(channel)),
        ("sender", Json::string(sender)),
        ("message_id", Json::string(message_id)),
        ("reason", Json::string("unpaired_sender")),
        ("detail", Json::string(detail)),
    ]);
    store
        .append_session_unmapped(
            &format!("channel:{channel}"),
            "hutch:channel",
            "unpaired sender refused",
            raw,
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn record_refusal(
    store: &Store,
    run_id: Option<&str>,
    channel: &str,
    reason: &str,
    raw: Json,
) -> Result<(), String> {
    match run_id {
        Some(run_id) => store
            .append_unmapped(run_id, "hutch:channel", reason, raw)
            .map(|_| ()),
        None => store
            .append_session_unmapped(&format!("channel:{channel}"), "hutch:channel", reason, raw)
            .map(|_| ()),
    }
    .map_err(|error| error.to_string())
}

pub fn record_marker(store: &Store, run_id: &str, reason: &str, raw: Json) -> Result<Json, String> {
    store
        .append_unmapped(run_id, "hutch:channel", reason, raw)
        .map_err(|error| error.to_string())
}

pub fn trim_title(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut title: String = collapsed
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        title.push('…');
        title
    }
}
