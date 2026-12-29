//! Gmail mailbox actions and their inverse undo records.

use crate::json::Json;

use super::super::super::service::MailService;
use super::super::super::types::{ActionKind, ActionOutcome, ActionRequest, MailError, MailResult};
use super::super::super::util;
use super::super::http;
use super::Gmail;

const MAX_MESSAGE_TARGETS: usize = 100;

fn label_delta(client: &Gmail, kind: &ActionKind) -> MailResult<(Vec<String>, Vec<String>)> {
    match kind {
        ActionKind::Archive => Ok((Vec::new(), vec!["INBOX".to_string()])),
        ActionKind::Read => Ok((Vec::new(), vec!["UNREAD".to_string()])),
        ActionKind::Unread => Ok((vec!["UNREAD".to_string()], Vec::new())),
        ActionKind::Label { name, remove } => {
            let id = client.resolve_label(name)?;
            if *remove {
                Ok((Vec::new(), vec![id]))
            } else {
                Ok((vec![id], Vec::new()))
            }
        }
        ActionKind::Move { folder } => {
            let id = client.resolve_label(folder)?;
            if id == "INBOX" {
                Ok((vec!["INBOX".to_string()], Vec::new()))
            } else {
                Ok((vec![id], vec!["INBOX".to_string()]))
            }
        }
    }
}

fn targets(request: &ActionRequest) -> MailResult<Vec<(&'static str, String)>> {
    if let Some(thread) = &request.thread_id {
        if thread.is_empty() {
            return Err(MailError::bad_request("thread_id must not be empty"));
        }
        return Ok(vec![("threads", thread.clone())]);
    }
    if request.message_ids.is_empty() {
        return Err(MailError::bad_request(
            "a mailbox action needs thread_id or message_ids",
        ));
    }
    if request.message_ids.len() > MAX_MESSAGE_TARGETS {
        return Err(MailError::bad_request(format!(
            "at most {MAX_MESSAGE_TARGETS} message ids may be changed at once"
        )));
    }
    Ok(request
        .message_ids
        .iter()
        .map(|id| ("messages", id.clone()))
        .collect())
}

fn modify(
    client: &Gmail,
    scope: &str,
    id: &str,
    added: &[String],
    removed: &[String],
) -> MailResult<()> {
    let body = Json::object(vec![
        ("addLabelIds", util::str_array(added)),
        ("removeLabelIds", util::str_array(removed)),
    ]);
    let path = format!("/{scope}/{}", util::url_encode(id));
    http::ensure_ok(client.post(&path, &body)?, "Gmail")?;
    Ok(())
}

pub fn apply_action(
    service: &MailService,
    account: &Json,
    request: &ActionRequest,
) -> MailResult<ActionOutcome> {
    let client = Gmail::client(service, account)?;
    let (added, removed) = label_delta(&client, &request.kind)?;
    let targets = targets(request)?;
    let mut entries = Vec::new();
    for (scope, id) in &targets {
        if let Err(error) = modify(&client, scope, id, &added, &removed) {
            let _ = rollback(&client, &entries);
            return Err(error);
        }
        entries.push(Json::object(vec![
            ("scope", Json::string(*scope)),
            ("id", Json::string(id)),
            ("added", util::str_array(&added)),
            ("removed", util::str_array(&removed)),
        ]));
    }
    let affected = targets.into_iter().map(|(_, id)| id).collect();
    let undo = Json::object(vec![
        ("kind", Json::string("labels")),
        ("entries", Json::Array(entries)),
    ]);
    Ok(ActionOutcome { affected, undo })
}

fn rollback(client: &Gmail, entries: &[Json]) -> MailResult<()> {
    for entry in entries.iter().rev() {
        let scope = util::str_field(entry, "scope");
        let id = util::str_field(entry, "id");
        let added = util::arr_strings(entry, "added");
        let removed = util::arr_strings(entry, "removed");
        modify(client, scope, id, &removed, &added)?;
    }
    Ok(())
}

pub fn undo_action(service: &MailService, account: &Json, undo: &Json) -> MailResult<Vec<String>> {
    let client = Gmail::client(service, account)?;
    let entries = undo
        .get("entries")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            MailError::new(
                500,
                "undo_corrupt",
                "the Gmail undo record is missing entries",
            )
        })?;
    let mut affected = Vec::new();
    for entry in entries {
        let scope = util::str_field(entry, "scope");
        let id = util::str_field(entry, "id");
        let added = util::arr_strings(entry, "added");
        let removed = util::arr_strings(entry, "removed");
        modify(&client, scope, id, &removed, &added)?;
        affected.push(id.to_string());
    }
    Ok(affected)
}

pub fn revoke(service: &MailService, token: Option<&str>) -> Json {
    let Some(token) = token.filter(|value| !value.is_empty()) else {
        return Json::object(vec![
            ("attempted", Json::from(false)),
            ("revoked", Json::from(false)),
            ("error", Json::string("no token was stored")),
        ]);
    };
    let body = crate::subscription::encoding::form(&[("token", token)]);
    let request = crate::provider::HttpRequest {
        method: "POST".to_string(),
        url: "https://oauth2.googleapis.com/revoke".to_string(),
        headers: vec![(
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        )],
        body: Some(body),
    };
    match service.transport.send(&request) {
        Ok(response) if (200..300).contains(&response.status) => Json::object(vec![
            ("attempted", Json::from(true)),
            ("revoked", Json::from(true)),
            ("error", Json::Null),
        ]),
        Ok(response) => Json::object(vec![
            ("attempted", Json::from(true)),
            ("revoked", Json::from(false)),
            (
                "error",
                Json::string(format!("Gmail revoke returned HTTP {}", response.status)),
            ),
        ]),
        Err(error) => Json::object(vec![
            ("attempted", Json::from(true)),
            ("revoked", Json::from(false)),
            (
                "error",
                Json::string(
                    service
                        .scrub_text(&error)
                        .chars()
                        .take(160)
                        .collect::<String>(),
                ),
            ),
        ]),
    }
}
