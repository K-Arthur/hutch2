//! Draft input parsing and attachment validation. Every field is bounded
//! before it can reach a provider or an approval payload.

use std::path::{Path, PathBuf};

use crate::json::Json;

use super::super::service::MailService;
use super::super::store;
use super::super::types::{MailError, MailResult};
use super::super::util;

#[derive(Clone, Debug)]
pub struct ParsedInput {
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
    pub intent: String,
}

pub fn cap_enabled(account: &Json, key: &str) -> bool {
    account
        .get("capabilities")
        .and_then(|caps| caps.get(key))
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

pub fn parse_input(
    service: &MailService,
    draft_id: &str,
    account: &Json,
    body: &Json,
    existing: Option<&Json>,
) -> MailResult<ParsedInput> {
    util::reject_unknown(
        body,
        &[
            "account_id",
            "from",
            "to",
            "cc",
            "bcc",
            "subject",
            "body",
            "attachments",
            "in_reply_to",
            "references",
            "thread_id",
            "intent",
        ],
        "draft",
    )?;
    let status = account.get("status").and_then(Json::as_str).unwrap_or("");
    if status == "disconnected" {
        return Err(MailError::conflict(
            "account_disconnected",
            "reconnect the account before editing its drafts",
        ));
    }
    if !cap_enabled(account, "draft") {
        return Err(MailError::conflict(
            "capability_unsupported",
            "this account cannot create drafts with its current permissions",
        ));
    }
    Ok(ParsedInput {
        from: parse_from(body, existing, util::str_field(account, "email"))?,
        to: recipients_for(body, "to", existing)?,
        cc: recipients_for(body, "cc", existing)?,
        bcc: recipients_for(body, "bcc", existing)?,
        subject: parse_subject(body, existing)?,
        body: parse_body_text(body, existing)?,
        attachments: parse_attachments_for(service, draft_id, body, existing)?,
        in_reply_to: reply_field(body, existing, "in_reply_to")?,
        references: references_for(body, existing)?,
        thread_id: reply_field(body, existing, "thread_id")?,
        intent: parse_intent(body, existing, draft_id),
    })
}

fn parse_from(body: &Json, existing: Option<&Json>, account_email: &str) -> MailResult<String> {
    match body.get("from") {
        None | Some(Json::Null) => Ok(existing
            .map(|draft| util::str_field(draft, "from").to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| account_email.to_string())),
        Some(_) => {
            let raw = util::required_text(body, "from", "draft")?;
            Ok(util::parse_address(&raw)?.1)
        }
    }
}

fn recipients_for(body: &Json, key: &str, existing: Option<&Json>) -> MailResult<Vec<String>> {
    if body.get(key).is_none()
        && let Some(draft) = existing
    {
        return Ok(util::arr_strings(draft, key));
    }
    util::recipient_list(body, key, false)
}

fn parse_subject(body: &Json, existing: Option<&Json>) -> MailResult<String> {
    match body.get("subject") {
        None | Some(Json::Null) => Ok(existing
            .map(|draft| util::str_field(draft, "subject").to_string())
            .unwrap_or_default()),
        Some(Json::String(value)) => {
            util::validate_header_text(value, "subject", util::MAX_SUBJECT_BYTES)
        }
        Some(_) => Err(MailError::bad_request("subject must be a string")),
    }
}

fn parse_body_text(body: &Json, existing: Option<&Json>) -> MailResult<String> {
    match body.get("body") {
        None | Some(Json::Null) => Ok(existing
            .map(|draft| util::str_field(draft, "body").to_string())
            .unwrap_or_default()),
        Some(Json::String(value)) => {
            if value.len() > util::MAX_BODY_BYTES {
                return Err(MailError::bad_request(
                    "body is larger than the 512 KiB draft limit",
                ));
            }
            Ok(value.clone())
        }
        Some(_) => Err(MailError::bad_request("body must be a string")),
    }
}

fn parse_attachments_for(
    service: &MailService,
    draft_id: &str,
    body: &Json,
    existing: Option<&Json>,
) -> MailResult<Vec<Json>> {
    match body.get("attachments") {
        None | Some(Json::Null) => Ok(existing
            .map(|draft| {
                draft
                    .get("attachments")
                    .and_then(Json::as_array)
                    .map(<[Json]>::to_vec)
                    .unwrap_or_default()
            })
            .unwrap_or_default()),
        Some(value) => parse_attachments(service, draft_id, value),
    }
}

fn parse_intent(body: &Json, existing: Option<&Json>, draft_id: &str) -> String {
    match body
        .get("intent")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => value.chars().take(500).collect(),
        None => existing
            .and_then(|draft| util::opt_str(draft, "intent"))
            .unwrap_or_else(|| format!("send the draft {draft_id}")),
    }
}

fn reply_field(body: &Json, existing: Option<&Json>, key: &str) -> MailResult<Option<String>> {
    match body.get(key) {
        None if existing.is_some() => Ok(existing.and_then(|draft| util::opt_str(draft, key))),
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => {
            if key == "in_reply_to" {
                Ok(Some(util::validate_message_id(value)?))
            } else {
                Ok(Some(util::validate_header_text(value, key, 320)?))
            }
        }
        Some(_) => Err(MailError::bad_request(format!("{key} must be a string"))),
    }
}

fn references_for(body: &Json, existing: Option<&Json>) -> MailResult<Vec<String>> {
    if body.get("references").is_none()
        && let Some(draft) = existing
    {
        return Ok(util::arr_strings(draft, "references"));
    }
    let items = match body.get("references") {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(items)) => items,
        Some(_) => return Err(MailError::bad_request("references must be an array")),
    };
    if items.len() > 50 {
        return Err(MailError::bad_request(
            "references has more than 50 message ids",
        ));
    }
    items
        .iter()
        .map(|item| {
            let value = item
                .as_str()
                .ok_or_else(|| MailError::bad_request("references items must be strings"))?;
            util::validate_message_id(value)
        })
        .collect()
}

fn parse_attachments(service: &MailService, draft_id: &str, value: &Json) -> MailResult<Vec<Json>> {
    let items = value
        .as_array()
        .ok_or_else(|| MailError::bad_request("attachments must be an array of workspace paths"))?;
    if items.len() > util::MAX_ATTACHMENTS {
        return Err(MailError::bad_request(format!(
            "at most {} attachments are allowed",
            util::MAX_ATTACHMENTS
        )));
    }
    let workspace = service
        .workspace()
        .canonicalize()
        .unwrap_or_else(|_| service.workspace());
    let mut out = Vec::new();
    let mut total = 0usize;
    for (index, item) in items.iter().enumerate() {
        let raw = item
            .as_str()
            .or_else(|| item.get("path").and_then(Json::as_str))
            .ok_or_else(|| MailError::bad_request("attachment must be a path string"))?;
        let (name, bytes) = read_workspace_file(&workspace, raw)?;
        total += bytes.len();
        if total > util::MAX_ATTACHMENT_TOTAL {
            return Err(MailError::bad_request(
                "attachments exceed the 20 MiB total limit",
            ));
        }
        let sha = crate::sha256::sha256_hex(&bytes);
        let stored = format!(
            "{draft_id}/{index}-{}",
            util::sanitize_token(&name, "attachment")
        );
        store::write_private(
            &store::attachments_dir(&service.app_data).join(&stored),
            &bytes,
        )?;
        out.push(Json::object(vec![
            ("name", Json::string(name)),
            ("content_type", Json::string(guess_mime(raw))),
            ("size_bytes", Json::from(bytes.len() as u64)),
            ("sha256", Json::string(sha)),
            ("stored_name", Json::string(stored)),
        ]));
    }
    Ok(out)
}

fn read_workspace_file(workspace: &Path, raw: &str) -> MailResult<(String, Vec<u8>)> {
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        workspace.join(raw)
    };
    let canonical = candidate
        .canonicalize()
        .map_err(|_| MailError::bad_request(format!("attachment {raw} does not exist")))?;
    if !canonical.starts_with(workspace) {
        return Err(MailError::bad_request(format!(
            "attachment {raw} is outside the workspace"
        )));
    }
    let metadata = std::fs::metadata(&canonical).map_err(|error| {
        MailError::bad_request(format!("cannot inspect attachment {raw}: {error}"))
    })?;
    if !metadata.is_file() {
        return Err(MailError::bad_request(format!(
            "attachment {raw} is not a file"
        )));
    }
    if metadata.len() > util::MAX_ATTACHMENT_BYTES as u64 {
        return Err(MailError::bad_request(format!(
            "attachment {raw} is larger than the 10 MiB attachment limit"
        )));
    }
    let bytes = std::fs::read(&canonical).map_err(|error| {
        MailError::bad_request(format!("cannot read attachment {raw}: {error}"))
    })?;
    let name = canonical
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment")
        .to_string();
    Ok((name, bytes))
}

fn guess_mime(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    match ext {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
    .to_string()
}
