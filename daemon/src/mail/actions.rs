//! Reversible mailbox actions with an expiry-bound undo record. Unsupported
//! operations are refused explicitly and never mapped to a different action.

use crate::json::Json;

use super::accounts;
use super::profile;
use super::providers;
use super::service::MailService;
use super::store;
use super::types::{ActionKind, ActionRequest, MailError, MailResult, ProviderKind};
use super::util;

const UNDO_TTL_SECONDS: u64 = 3600;
const KEEP_ACTIONS: usize = 200;

pub fn apply(service: &MailService, body: &Json) -> MailResult<Json> {
    let (account_id, request, label) = parse_request(body)?;
    let account = accounts::find(service, &account_id)?;
    check_account(service, &account, &request.kind)?;
    let outcome = providers::apply_action(service, &account, &request)?;
    let now = crate::time::now_rfc3339();
    let expires_at =
        crate::time::add_seconds(&now, UNDO_TTL_SECONDS).unwrap_or_else(|| now.clone());
    let action_id = store::new_id("act");
    let record = Json::object(vec![
        ("action_id", Json::string(&action_id)),
        ("account_id", Json::string(&account_id)),
        ("action", Json::string(request.kind.name())),
        ("label", Json::from(label)),
        ("state", Json::string("applied")),
        ("affected", util::str_array(&outcome.affected)),
        ("undo", outcome.undo),
        ("applied_at", Json::string(&now)),
        ("expires_at", Json::string(&expires_at)),
        ("undone_at", Json::Null),
    ]);
    let _guard = service.lock_store();
    let (mut actions, _) = store::load_list(&service.app_data, "actions.json")?;
    actions.push(record.clone());
    if actions.len() > KEEP_ACTIONS {
        let drop_count = actions.len() - KEEP_ACTIONS;
        actions.drain(0..drop_count);
    }
    store::save_list(
        &service.app_data,
        "actions.json",
        "actions",
        &actions,
        Vec::new(),
    )?;
    drop(_guard);
    service.emit(
        "mail.action.applied",
        Json::object(vec![
            ("action_id", Json::string(&action_id)),
            ("account_id", Json::string(&account_id)),
            ("action", Json::string(request.kind.name())),
            ("affected", Json::from(outcome.affected.len() as u64)),
        ]),
    );
    Ok(action_view(&record, "applied", &outcome.affected))
}

pub fn undo(service: &MailService, action_id: &str) -> MailResult<Json> {
    let action = load_action(service, action_id)?;
    let state = util::str_field(&action, "state");
    if state == "undone" {
        let affected = util::arr_strings(&action, "affected");
        return Ok(action_view(&action, "undone", &affected));
    }
    let expires_at = util::str_field(&action, "expires_at");
    let now = crate::time::now_rfc3339();
    if crate::time::duration_until(expires_at).is_none() || expires_at <= now.as_str() {
        return Err(MailError::new(
            410,
            "undo_expired",
            "the undo window for this mailbox action has expired",
        ));
    }
    let account_id = util::str_field(&action, "account_id");
    let account = accounts::find(service, account_id)?;
    if util::str_field(&account, "status") == "disconnected" {
        return Err(MailError::conflict(
            "account_disconnected",
            "reconnect the account before undoing this action",
        ));
    }
    let undo = action.get("undo").cloned().unwrap_or(Json::Null);
    let affected = providers::undo_action(service, &account, &undo)?;
    let _guard = service.lock_store();
    let (mut actions, _) = store::load_list(&service.app_data, "actions.json")?;
    let Some(slot) = store::find_item_mut(&mut actions, "action_id", action_id) else {
        return Err(MailError::not_found(
            "action_not_found",
            "mailbox action does not exist",
        ));
    };
    service_set(slot, "state", Json::string("undone"));
    service_set(slot, "undone_at", Json::string(&now));
    service_set(slot, "affected", util::str_array(&affected));
    let updated = slot.clone();
    store::save_list(
        &service.app_data,
        "actions.json",
        "actions",
        &actions,
        Vec::new(),
    )?;
    drop(_guard);
    service.emit(
        "mail.action.undone",
        Json::object(vec![
            ("action_id", Json::string(action_id)),
            ("account_id", Json::string(account_id)),
            ("affected", Json::from(affected.len() as u64)),
        ]),
    );
    Ok(action_view(&updated, "undone", &affected))
}

fn load_action(service: &MailService, action_id: &str) -> MailResult<Json> {
    let (actions, _) = store::load_list(&service.app_data, "actions.json")?;
    store::find_item(&actions, "action_id", action_id)
        .cloned()
        .ok_or_else(|| {
            MailError::not_found(
                "action_not_found",
                format!("mailbox action {action_id} does not exist"),
            )
        })
}

fn action_view(action: &Json, state: &str, affected: &[String]) -> Json {
    let mut fields = vec![
        (
            "action_id",
            Json::string(util::str_field(action, "action_id")),
        ),
        (
            "account_id",
            Json::string(util::str_field(action, "account_id")),
        ),
        ("action", Json::string(util::str_field(action, "action"))),
        ("state", Json::string(state)),
        ("affected", util::str_array(affected)),
        (
            "applied_at",
            action.get("applied_at").cloned().unwrap_or(Json::Null),
        ),
        (
            "expires_at",
            action.get("expires_at").cloned().unwrap_or(Json::Null),
        ),
    ];
    if let Some(label) = action
        .get("label")
        .filter(|value| !matches!(value, Json::Null))
    {
        fields.push(("label", label.clone()));
    }
    Json::object(fields)
}

fn parse_request(body: &Json) -> MailResult<(String, ActionRequest, Option<String>)> {
    util::reject_unknown(
        body,
        &[
            "account_id",
            "action",
            "thread_id",
            "message_ids",
            "label",
            "folder",
            "remove",
        ],
        "mailbox action",
    )?;
    let account_id = util::required_text(body, "account_id", "mailbox action")?;
    let action_name = util::required_text(body, "action", "mailbox action")?;
    let thread_id = util::optional_text(body, "thread_id", "mailbox action")?;
    let message_ids = match body.get("message_ids") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| MailError::bad_request("message_ids items must be strings"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(MailError::bad_request("message_ids must be an array")),
    };
    if thread_id.is_none() && message_ids.is_empty() {
        return Err(MailError::bad_request(
            "a mailbox action needs thread_id or message_ids",
        ));
    }
    let label_text = util::optional_text(body, "label", "mailbox action")?;
    let folder_text = util::optional_text(body, "folder", "mailbox action")?;
    let remove = util::optional_bool(body, "remove", "mailbox action")?.unwrap_or(false);
    let kind = parse_kind(
        &action_name,
        label_text.as_deref(),
        folder_text.as_deref(),
        remove,
    )?;
    Ok((
        account_id,
        ActionRequest {
            kind,
            thread_id,
            message_ids,
            folder: folder_text,
        },
        label_text,
    ))
}

fn parse_kind(
    action_name: &str,
    label: Option<&str>,
    folder: Option<&str>,
    remove: bool,
) -> MailResult<ActionKind> {
    Ok(match action_name {
        "archive" => ActionKind::Archive,
        "read" | "mark_read" => ActionKind::Read,
        "unread" | "mark_unread" => ActionKind::Unread,
        "label" => ActionKind::Label {
            name: label
                .ok_or_else(|| MailError::bad_request("label is required for the label action"))?
                .to_string(),
            remove,
        },
        "move" => ActionKind::Move {
            folder: folder
                .ok_or_else(|| MailError::bad_request("folder is required for the move action"))?
                .to_string(),
        },
        other => {
            return Err(MailError::bad_request(format!(
                "unknown mailbox action {other}; use archive, read, unread, label or move"
            )));
        }
    })
}

fn check_account(service: &MailService, account: &Json, kind: &ActionKind) -> MailResult<()> {
    let status = util::str_field(account, "status");
    if status == "disconnected" {
        return Err(MailError::conflict(
            "account_disconnected",
            "reconnect the account before changing its mailbox",
        ));
    }
    if status == "expired" {
        return Err(MailError::conflict(
            "account_expired",
            "reconnect the account before changing its mailbox",
        ));
    }
    let provider = profile::resolve_account_provider(account).unwrap_or(ProviderKind::ImapSmtp);
    let capability = match kind {
        ActionKind::Archive => "archive",
        ActionKind::Read | ActionKind::Unread => "mark_read",
        ActionKind::Label { .. } => "label",
        ActionKind::Move { .. } => {
            if provider == ProviderKind::ImapSmtp {
                "folder"
            } else {
                "archive"
            }
        }
    };
    if !drafts_capability(account, capability) {
        return Err(MailError::conflict(
            "capability_unsupported",
            format!(
                "{} does not support this {} action on this account with its current permissions",
                provider.label(),
                kind.name()
            ),
        ));
    }
    let _ = service;
    Ok(())
}

fn drafts_capability(account: &Json, key: &str) -> bool {
    account
        .get("capabilities")
        .and_then(|caps| caps.get(key))
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

fn service_set(item: &mut Json, key: &str, value: Json) {
    if let Json::Object(entries) = item {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
}
