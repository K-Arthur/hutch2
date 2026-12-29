//! IMAP mailbox actions: read/unread flags and folder archive/move with an
//! inverse undo record. Labels are not supported and never silently mapped.

use crate::json::Json;

use super::super::super::service::MailService;
use super::super::super::types::{ActionKind, ActionOutcome, ActionRequest, MailError, MailResult};
use super::super::super::util;
use super::ops::map_imap_error;
use super::read::{decode_uid_id, encode_uid_id, find_uids_by_message_id, flags_for};
use super::thread::thread_uids;
use super::{ImapConfig, escape_quoted, imap_command, listed_folders};

pub fn apply_action(
    service: &MailService,
    account: &Json,
    request: &ActionRequest,
) -> MailResult<ActionOutcome> {
    let config = super::config_from_account(service, account)?;
    match &request.kind {
        ActionKind::Read | ActionKind::Unread => {
            let desired = matches!(request.kind, ActionKind::Read);
            apply_seen(&config, request, desired)
        }
        ActionKind::Archive => {
            let target = archive_folder(&config)?;
            apply_move(&config, request, &target)
        }
        ActionKind::Move { folder } => {
            let target = resolve_folder(&config, folder)?;
            apply_move(&config, request, &target)
        }
        ActionKind::Label { .. } => Err(MailError::conflict(
            "capability_unsupported",
            "IMAP accounts have folders, not labels; use move with a folder",
        )),
    }
}

fn resolve_folder(config: &ImapConfig, wanted: &str) -> MailResult<String> {
    let folders = listed_folders(config).map_err(|error| map_imap_error(error, "IMAP"))?;
    folders
        .iter()
        .find(|folder| folder.id == wanted || folder.name.eq_ignore_ascii_case(wanted))
        .map(|folder| folder.name.clone())
        .ok_or_else(|| {
            MailError::not_found(
                "folder_not_found",
                format!("IMAP account has no folder named {wanted}"),
            )
        })
}

fn archive_folder(config: &ImapConfig) -> MailResult<String> {
    let folders = listed_folders(config).map_err(|error| map_imap_error(error, "IMAP"))?;
    folders
        .iter()
        .find(|folder| {
            folder.role.as_deref() == Some("archive") || folder.name.eq_ignore_ascii_case("archive")
        })
        .map(|folder| folder.name.clone())
        .ok_or_else(|| {
            MailError::conflict(
                "capability_unsupported",
                "this IMAP account has no Archive folder",
            )
        })
}

fn targets(config: &ImapConfig, request: &ActionRequest) -> MailResult<Vec<(String, u32)>> {
    if !request.message_ids.is_empty() {
        if request.message_ids.len() > 100 {
            return Err(MailError::bad_request(
                "at most 100 messages may be changed at once",
            ));
        }
        return request
            .message_ids
            .iter()
            .map(|id| decode_uid_id(id))
            .collect();
    }
    let thread_id = request
        .thread_id
        .as_deref()
        .ok_or_else(|| MailError::bad_request("a mailbox action needs thread_id or message_ids"))?;
    let folder = request
        .folder
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "INBOX".to_string());
    let uids = thread_uids(config, &folder, thread_id)?;
    if uids.is_empty() {
        return Err(MailError::not_found(
            "thread_not_found",
            format!("IMAP folder {folder} has no thread {thread_id}"),
        ));
    }
    Ok(uids.into_iter().map(|uid| (folder.clone(), uid)).collect())
}

fn apply_seen(
    config: &ImapConfig,
    request: &ActionRequest,
    desired: bool,
) -> MailResult<ActionOutcome> {
    let targets = targets(config, request)?;
    let mut entries = Vec::new();
    let mut affected = Vec::new();
    for (folder, uid) in &targets {
        let result = set_seen(config, folder, *uid, desired, &mut entries);
        if let Err(error) = result {
            rollback(config, &entries);
            return Err(error);
        }
        affected.push(encode_uid_id(folder, *uid));
    }
    Ok(ActionOutcome {
        affected,
        undo: Json::object(vec![
            ("kind", Json::string("imap")),
            ("entries", Json::Array(entries)),
        ]),
    })
}

fn set_seen(
    config: &ImapConfig,
    folder: &str,
    uid: u32,
    desired: bool,
    entries: &mut Vec<Json>,
) -> MailResult<()> {
    let (previous, _) = flags_for(config, folder, uid)?;
    let op = if desired { "+" } else { "-" };
    let command = format!("UID STORE {uid} {op}FLAGS.SILENT (\\Seen)");
    imap_command(config, folder, &command).map_err(|error| map_imap_error(error, "IMAP"))?;
    entries.push(Json::object(vec![
        ("kind", Json::string("seen")),
        ("folder", Json::string(folder)),
        ("uid", Json::from(uid)),
        ("previous_seen", Json::from(previous)),
        ("affected", Json::string(encode_uid_id(folder, uid))),
    ]));
    Ok(())
}

fn apply_move(
    config: &ImapConfig,
    request: &ActionRequest,
    target_folder: &str,
) -> MailResult<ActionOutcome> {
    let targets = targets(config, request)?;
    let mut entries = Vec::new();
    let mut affected = Vec::new();
    for (folder, uid) in &targets {
        match move_one(config, folder, *uid, target_folder, &mut entries) {
            Ok(id) => affected.push(id),
            Err(error) => {
                rollback(config, &entries);
                return Err(error);
            }
        }
    }
    Ok(ActionOutcome {
        affected,
        undo: Json::object(vec![
            ("kind", Json::string("imap")),
            ("entries", Json::Array(entries)),
        ]),
    })
}

fn message_id_of(config: &ImapConfig, folder: &str, uid: u32) -> MailResult<Option<String>> {
    let command = format!("UID FETCH {uid} (BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])");
    let output =
        imap_command(config, folder, &command).map_err(|error| map_imap_error(error, "IMAP"))?;
    let Some(bytes) = super::extract_literal(&output) else {
        return Ok(None);
    };
    let headers = super::super::super::mime::parse_headers(&bytes);
    let map = super::super::super::mime::header_map(&headers);
    Ok(map
        .get("message-id")
        .map(|value| value.trim().trim_matches(['<', '>']).to_string())
        .filter(|value| !value.is_empty()))
}

fn move_one(
    config: &ImapConfig,
    folder: &str,
    uid: u32,
    target_folder: &str,
    entries: &mut Vec<Json>,
) -> MailResult<String> {
    let message_id = message_id_of(config, folder, uid)?;
    let quoted = format!("\"{}\"", escape_quoted(target_folder));
    let command = format!("UID MOVE {uid} {quoted}");
    if imap_command(config, folder, &command).is_err() {
        copy_and_delete(config, folder, uid, &quoted)?;
    }
    let new_uid = message_id
        .as_deref()
        .and_then(|id| find_uids_by_message_id(config, target_folder, id).ok())
        .and_then(|uids| uids.first().copied())
        .unwrap_or(uid);
    entries.push(Json::object(vec![
        ("kind", Json::string("move")),
        ("folder", Json::string(target_folder)),
        ("previous_folder", Json::string(folder)),
        ("message_id", Json::from(message_id)),
        ("uid", Json::from(new_uid)),
        (
            "affected",
            Json::string(encode_uid_id(target_folder, new_uid)),
        ),
    ]));
    Ok(encode_uid_id(target_folder, new_uid))
}

fn copy_and_delete(
    config: &ImapConfig,
    folder: &str,
    uid: u32,
    target_quoted: &str,
) -> MailResult<()> {
    let commands = [
        format!("UID COPY {uid} {target_quoted}"),
        format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"),
        format!("UID EXPUNGE {uid}"),
    ];
    for command in commands {
        imap_command(config, folder, &command).map_err(|error| map_imap_error(error, "IMAP"))?;
    }
    Ok(())
}

pub fn undo_action(service: &MailService, account: &Json, undo: &Json) -> MailResult<Vec<String>> {
    let config = super::config_from_account(service, account)?;
    let entries = undo
        .get("entries")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            MailError::new(
                500,
                "undo_corrupt",
                "the IMAP undo record is missing entries",
            )
        })?;
    let mut affected = Vec::new();
    for entry in entries.iter().rev() {
        let kind = util::str_field(entry, "kind");
        match kind {
            "seen" => {
                let folder = util::str_field(entry, "folder");
                let uid = entry.get("uid").and_then(Json::as_u32).unwrap_or(0);
                let previous = entry
                    .get("previous_seen")
                    .and_then(Json::as_bool)
                    .unwrap_or(false);
                let op = if previous { "+" } else { "-" };
                let command = format!("UID STORE {uid} {op}FLAGS.SILENT (\\Seen)");
                imap_command(&config, folder, &command)
                    .map_err(|error| map_imap_error(error, "IMAP"))?;
                affected.push(encode_uid_id(folder, uid));
            }
            "move" => {
                let folder = util::str_field(entry, "folder");
                let target = util::str_field(entry, "previous_folder");
                let message_id = util::opt_str(entry, "message_id");
                let uid = resolve_undo_uid(&config, folder, entry, message_id.as_deref())?;
                let quoted = format!("\"{}\"", escape_quoted(target));
                move_undo(&config, folder, uid, &quoted)?;
                let new_uid = message_id
                    .as_deref()
                    .and_then(|id| find_uids_by_message_id(&config, target, id).ok())
                    .and_then(|uids| uids.first().copied())
                    .unwrap_or(uid);
                affected.push(encode_uid_id(target, new_uid));
            }
            _ => {
                return Err(MailError::new(
                    500,
                    "undo_corrupt",
                    format!("unknown IMAP undo entry kind {kind}"),
                ));
            }
        }
    }
    Ok(affected)
}

fn resolve_undo_uid(
    config: &ImapConfig,
    folder: &str,
    entry: &Json,
    message_id: Option<&str>,
) -> MailResult<u32> {
    if let Some(id) = message_id {
        let uids = find_uids_by_message_id(config, folder, id)?;
        if let Some(uid) = uids.first() {
            return Ok(*uid);
        }
    }
    entry
        .get("uid")
        .and_then(Json::as_u32)
        .ok_or_else(|| MailError::new(500, "undo_corrupt", "the IMAP undo entry has no uid"))
}

fn move_undo(config: &ImapConfig, folder: &str, uid: u32, target_quoted: &str) -> MailResult<()> {
    let command = format!("UID MOVE {uid} {target_quoted}");
    if imap_command(config, folder, &command).is_err() {
        copy_and_delete(config, folder, uid, target_quoted)?;
    }
    Ok(())
}

fn rollback(config: &ImapConfig, entries: &[Json]) {
    for entry in entries.iter().rev() {
        let kind = util::str_field(entry, "kind");
        match kind {
            "seen" => {
                let folder = util::str_field(entry, "folder");
                let uid = entry.get("uid").and_then(Json::as_u32).unwrap_or(0);
                let previous = entry
                    .get("previous_seen")
                    .and_then(Json::as_bool)
                    .unwrap_or(false);
                let op = if previous { "+" } else { "-" };
                let _ = imap_command(
                    config,
                    folder,
                    &format!("UID STORE {uid} {op}FLAGS.SILENT (\\Seen)"),
                );
            }
            "move" => {
                let folder = util::str_field(entry, "folder");
                let target = util::str_field(entry, "previous_folder");
                let quoted = format!("\"{}\"", escape_quoted(target));
                let message_id = util::opt_str(entry, "message_id");
                if let Ok(uid) = resolve_undo_uid(config, folder, entry, message_id.as_deref()) {
                    let _ = move_undo(config, folder, uid, &quoted);
                }
            }
            _ => {}
        }
    }
}
