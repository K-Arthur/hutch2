//! Frozen draft snapshots, approval-bound digests and review formatting.

use std::path::Path;

use crate::json::Json;

use super::super::store;
use super::super::types::{MailError, MailResult};
use super::super::util;
use super::ParsedInput;

#[derive(Clone, Debug)]
pub struct DraftSnapshot {
    pub draft_id: String,
    pub account_id: String,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<Json>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub thread_id: Option<String>,
    pub message_id: String,
    pub intent: String,
    pub digest: String,
}

impl DraftSnapshot {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("draft_id", Json::string(&self.draft_id)),
            ("account_id", Json::string(&self.account_id)),
            ("from", Json::string(&self.from)),
            ("to", util::str_array(&self.to)),
            ("cc", util::str_array(&self.cc)),
            ("bcc", util::str_array(&self.bcc)),
            ("subject", Json::string(&self.subject)),
            ("body", Json::string(&self.body)),
            ("attachments", Json::Array(self.attachments.clone())),
            ("in_reply_to", Json::from(self.in_reply_to.clone())),
            ("references", util::str_array(&self.references)),
            ("thread_id", Json::from(self.thread_id.clone())),
            ("message_id", Json::string(&self.message_id)),
            ("intent", Json::string(&self.intent)),
            ("digest", Json::string(&self.digest)),
        ])
    }

    pub fn from_json(value: &Json) -> Self {
        let text = |key: &str| util::opt_str(value, key);
        Self {
            draft_id: util::str_field(value, "draft_id").to_string(),
            account_id: util::str_field(value, "account_id").to_string(),
            from: util::str_field(value, "from").to_string(),
            to: util::arr_strings(value, "to"),
            cc: util::arr_strings(value, "cc"),
            bcc: util::arr_strings(value, "bcc"),
            subject: util::str_field(value, "subject").to_string(),
            body: util::str_field(value, "body").to_string(),
            attachments: value
                .get("attachments")
                .and_then(Json::as_array)
                .map(<[Json]>::to_vec)
                .unwrap_or_default(),
            in_reply_to: text("in_reply_to"),
            references: util::arr_strings(value, "references"),
            thread_id: text("thread_id"),
            message_id: util::str_field(value, "message_id").to_string(),
            intent: util::str_field(value, "intent").to_string(),
            digest: util::str_field(value, "digest").to_string(),
        }
    }
}

pub fn new_record(draft_id: &str, account: &Json, input: &ParsedInput, now: &str) -> Json {
    let account_id = util::str_field(account, "id");
    let message_id = message_id_for(draft_id, &input.from);
    Json::object(vec![
        ("id", Json::string(draft_id)),
        ("account_id", Json::string(account_id)),
        ("from", Json::string(&input.from)),
        ("to", util::str_array(&input.to)),
        ("cc", util::str_array(&input.cc)),
        ("bcc", util::str_array(&input.bcc)),
        ("subject", Json::string(&input.subject)),
        ("body", Json::string(&input.body)),
        ("attachments", Json::Array(input.attachments.clone())),
        ("in_reply_to", Json::from(input.in_reply_to.clone())),
        ("references", util::str_array(&input.references)),
        ("thread_id", Json::from(input.thread_id.clone())),
        ("message_id", Json::string(message_id)),
        ("intent", Json::string(&input.intent)),
        ("state", Json::string("draft")),
        ("approval_id", Json::Null),
        ("last_send", Json::Null),
        ("created_at", Json::string(now)),
        ("updated_at", Json::string(now)),
    ])
}

pub fn apply_patch(current: &Json, input: &ParsedInput, now: &str) -> Json {
    let mut next = current.clone();
    for (key, value) in [
        ("from", Json::string(&input.from)),
        ("to", util::str_array(&input.to)),
        ("cc", util::str_array(&input.cc)),
        ("bcc", util::str_array(&input.bcc)),
        ("subject", Json::string(&input.subject)),
        ("body", Json::string(&input.body)),
        ("attachments", Json::Array(input.attachments.clone())),
        ("in_reply_to", Json::from(input.in_reply_to.clone())),
        ("references", util::str_array(&input.references)),
        ("thread_id", Json::from(input.thread_id.clone())),
        ("intent", Json::string(&input.intent)),
        ("state", Json::string("draft")),
        ("updated_at", Json::string(now)),
    ] {
        set(&mut next, key, value);
    }
    next
}

fn message_id_for(draft_id: &str, from: &str) -> String {
    let domain = from
        .rsplit_once('@')
        .map(|(_, domain)| domain.to_string())
        .filter(|value| !value.is_empty() && !value.contains(' '))
        .unwrap_or_else(|| "hutch.local".to_string());
    format!("{draft_id}@{domain}")
}

pub fn set(item: &mut Json, key: &str, value: Json) {
    if let Json::Object(entries) = item {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
}

pub fn draft_digest(snapshot: &DraftSnapshot) -> String {
    let attachments = snapshot
        .attachments
        .iter()
        .map(|item| {
            Json::object(vec![
                ("name", Json::string(util::str_field(item, "name"))),
                (
                    "content_type",
                    Json::string(util::str_field(item, "content_type")),
                ),
                ("sha256", Json::string(util::str_field(item, "sha256"))),
                (
                    "size_bytes",
                    item.get("size_bytes").cloned().unwrap_or(Json::from(0u64)),
                ),
            ])
        })
        .collect();
    let canonical = Json::object(vec![
        ("account_id", Json::string(&snapshot.account_id)),
        ("from", Json::string(&snapshot.from)),
        ("to", util::str_array(&snapshot.to)),
        ("cc", util::str_array(&snapshot.cc)),
        ("bcc", util::str_array(&snapshot.bcc)),
        ("subject", Json::string(&snapshot.subject)),
        ("body", Json::string(&snapshot.body)),
        ("attachments", Json::Array(attachments)),
        ("in_reply_to", Json::from(snapshot.in_reply_to.clone())),
        ("references", util::str_array(&snapshot.references)),
        ("thread_id", Json::from(snapshot.thread_id.clone())),
        ("message_id", Json::string(&snapshot.message_id)),
    ]);
    crate::sha256::sha256_hex(canonical.to_string().as_bytes())
}

pub fn snapshot_at(app_data: &Path, draft: &Json) -> MailResult<DraftSnapshot> {
    let attachments = draft
        .get("attachments")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    for item in &attachments {
        verify_attachment_at(app_data, item)?;
    }
    let mut snapshot = DraftSnapshot {
        draft_id: util::str_field(draft, "id").to_string(),
        account_id: util::str_field(draft, "account_id").to_string(),
        from: util::str_field(draft, "from").to_string(),
        to: util::arr_strings(draft, "to"),
        cc: util::arr_strings(draft, "cc"),
        bcc: util::arr_strings(draft, "bcc"),
        subject: util::str_field(draft, "subject").to_string(),
        body: util::str_field(draft, "body").to_string(),
        attachments,
        in_reply_to: util::opt_str(draft, "in_reply_to"),
        references: util::arr_strings(draft, "references"),
        thread_id: util::opt_str(draft, "thread_id"),
        message_id: util::str_field(draft, "message_id").to_string(),
        intent: util::str_field(draft, "intent").to_string(),
        digest: String::new(),
    };
    snapshot.digest = draft_digest(&snapshot);
    Ok(snapshot)
}

fn verify_attachment_at(app_data: &Path, item: &Json) -> MailResult<()> {
    if util::str_field(item, "name").is_empty() || util::str_field(item, "sha256").is_empty() {
        return Err(MailError::new(
            500,
            "draft_corrupt",
            "a draft attachment has no digest",
        ));
    }
    let _ = load_attachment_bytes_at(app_data, item)?;
    Ok(())
}

pub fn load_attachment_bytes_at(app_data: &Path, item: &Json) -> MailResult<Vec<u8>> {
    let stored = util::str_field(item, "stored_name");
    if stored.is_empty() || stored.contains("..") || stored.starts_with('/') {
        return Err(MailError::new(
            500,
            "draft_corrupt",
            "a draft attachment path is invalid",
        ));
    }
    let path = store::attachments_dir(app_data).join(stored);
    let bytes = std::fs::read(&path).map_err(|error| {
        MailError::new(
            500,
            "attachment_missing",
            format!("cannot read a draft attachment: {error}"),
        )
    })?;
    if crate::sha256::sha256_hex(&bytes) != util::str_field(item, "sha256") {
        return Err(MailError::conflict(
            "attachment_changed",
            "a draft attachment changed after it was saved; remove and re-add it",
        ));
    }
    Ok(bytes)
}

fn list_line(label: &str, values: &[String]) -> String {
    if values.is_empty() {
        format!("{label}: (none)")
    } else {
        format!("{label}: {}", values.join(", "))
    }
}

pub fn review_text(snapshot: &DraftSnapshot, provider_label: &str) -> String {
    let body_preview = if snapshot.body.len() <= 4000 {
        snapshot.body.clone()
    } else {
        let mut end = 4000;
        while end > 0 && !snapshot.body.is_char_boundary(end) {
            end -= 1;
        }
        format!(
            "{}\n[body preview truncated; full body sha256 {}]",
            &snapshot.body[..end],
            crate::sha256::sha256_hex(snapshot.body.as_bytes())
        )
    };
    let mut out = format!(
        "From: {} via {}\n{}\n{}\n{}\n",
        snapshot.from,
        provider_label,
        list_line("To", &snapshot.to),
        list_line("Cc", &snapshot.cc),
        list_line("Bcc", &snapshot.bcc)
    );
    out.push_str(&format!("Subject: {}\n", snapshot.subject));
    if snapshot.attachments.is_empty() {
        out.push_str("Attachments: (none)\n");
    } else {
        out.push_str("Attachments:\n");
        for item in &snapshot.attachments {
            out.push_str(&format!(
                "- {} ({} bytes, sha256 {})\n",
                util::str_field(item, "name"),
                item.get("size_bytes").and_then(Json::as_u64).unwrap_or(0),
                util::str_field(item, "sha256")
            ));
        }
    }
    out.push_str(&format!("Payload sha256: {}\n", snapshot.digest));
    out.push_str(&format!("Body:\n{body_preview}"));
    out
}

pub fn review_summary(snapshot: &DraftSnapshot) -> (String, bool) {
    let recipient = snapshot
        .to
        .first()
        .cloned()
        .or_else(|| snapshot.cc.first().cloned())
        .or_else(|| snapshot.bcc.first().cloned())
        .unwrap_or_else(|| "no recipient".to_string());
    let extra = snapshot.to.len() + snapshot.cc.len() + snapshot.bcc.len();
    let suffix = if extra > 1 {
        format!(" (+{} more)", extra - 1)
    } else {
        String::new()
    };
    let text = format!(
        "Email from {} to {}{} — \"{}\"",
        snapshot.from, recipient, suffix, snapshot.subject
    );
    let truncated = text.chars().count() > 240;
    (text.chars().take(240).collect(), truncated)
}
