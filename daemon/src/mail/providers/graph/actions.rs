//! Microsoft Graph mailbox actions with inverse undo records. Every change is
//! applied per message and rolled back if a later message in the batch fails.

use crate::json::Json;

use super::super::super::service::MailService;
use super::super::super::types::{ActionKind, ActionOutcome, ActionRequest, MailError, MailResult};
use super::super::super::util;
use super::super::http;
use super::Graph;

const MAX_TARGETS: usize = 100;

pub fn apply_action(
    service: &MailService,
    account: &Json,
    request: &ActionRequest,
) -> MailResult<ActionOutcome> {
    let client = Graph::client(service, account)?;
    let ids = target_ids(&client, request)?;
    let entries = match &request.kind {
        ActionKind::Read | ActionKind::Unread => {
            let desired = matches!(request.kind, ActionKind::Read);
            set_read(&client, &ids, desired, &mut Vec::new())?
        }
        ActionKind::Archive => {
            let folder = archive_folder(&client)?;
            move_messages(&client, &ids, &folder)?
        }
        ActionKind::Move { folder } => {
            let target = resolve_folder(&client, folder)?;
            move_messages(&client, &ids, &target)?
        }
        ActionKind::Label { name, remove } => set_category(&client, &ids, name, *remove)?,
    };
    let affected = entries
        .iter()
        .filter_map(|entry| util::opt_str(entry, "affected"))
        .collect();
    let undo = Json::object(vec![
        ("kind", Json::string("graph")),
        ("entries", Json::Array(entries)),
    ]);
    Ok(ActionOutcome { affected, undo })
}

fn target_ids(client: &Graph, request: &ActionRequest) -> MailResult<Vec<String>> {
    if !request.message_ids.is_empty() {
        if request.message_ids.len() > MAX_TARGETS {
            return Err(MailError::bad_request(format!(
                "at most {MAX_TARGETS} messages may be changed at once"
            )));
        }
        return Ok(request.message_ids.clone());
    }
    let thread_id = request
        .thread_id
        .as_deref()
        .ok_or_else(|| MailError::bad_request("a mailbox action needs thread_id or message_ids"))?;
    let escaped = thread_id.replace('\'', "''");
    let filter = format!("conversationId eq '{escaped}'");
    let path = format!(
        "/me/messages?$filter={}&$top={MAX_TARGETS}&$select=id",
        util::url_encode(&filter)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    let ids: Vec<String> = doc
        .get("value")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| util::opt_str(item, "id"))
        .collect();
    if ids.is_empty() {
        return Err(MailError::not_found(
            "thread_not_found",
            format!("Microsoft 365 conversation {thread_id} has no messages"),
        ));
    }
    Ok(ids)
}

fn archive_folder(client: &Graph) -> MailResult<String> {
    let folders = client.folders_raw()?;
    folders
        .iter()
        .find(|folder| {
            folder
                .role
                .as_deref()
                .is_some_and(|role| role.eq_ignore_ascii_case("archive"))
                || folder.name.eq_ignore_ascii_case("archive")
        })
        .map(|folder| folder.id.clone())
        .ok_or_else(|| {
            MailError::conflict(
                "capability_unsupported",
                "this Microsoft 365 mailbox has no Archive folder",
            )
        })
}

fn resolve_folder(client: &Graph, wanted: &str) -> MailResult<String> {
    let folders = client.folders_raw()?;
    folders
        .iter()
        .find(|folder| folder.id == wanted || folder.name.eq_ignore_ascii_case(wanted))
        .map(|folder| folder.id.clone())
        .ok_or_else(|| {
            MailError::not_found(
                "folder_not_found",
                format!("Microsoft 365 has no folder named {wanted}"),
            )
        })
}

fn message_field(client: &Graph, id: &str, select: &str) -> MailResult<Json> {
    let path = format!(
        "/me/messages/{}?$select={}",
        util::url_encode(id),
        util::url_encode(select)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    reply.json()
}

fn set_read(
    client: &Graph,
    ids: &[String],
    desired: bool,
    _unused: &mut Vec<Json>,
) -> MailResult<Vec<Json>> {
    let mut entries = Vec::new();
    for id in ids {
        if let Err(error) = apply_read(client, id, desired, &mut entries) {
            rollback(client, &entries);
            return Err(error);
        }
    }
    Ok(entries)
}

fn apply_read(client: &Graph, id: &str, desired: bool, entries: &mut Vec<Json>) -> MailResult<()> {
    let current = message_field(client, id, "id,isRead")?;
    let previous = current
        .get("isRead")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let body = Json::object(vec![("isRead", Json::from(desired))]);
    let path = format!("/me/messages/{}", util::url_encode(id));
    http::ensure_ok(client.send_json("PATCH", &path, &body)?, "Microsoft 365")?;
    entries.push(Json::object(vec![
        ("kind", Json::string("read")),
        ("id", Json::string(id)),
        ("affected", Json::string(id)),
        ("previous", Json::from(previous)),
    ]));
    Ok(())
}

fn move_messages(client: &Graph, ids: &[String], folder: &str) -> MailResult<Vec<Json>> {
    let mut entries = Vec::new();
    for id in ids {
        if let Err(error) = apply_move(client, id, folder, &mut entries) {
            rollback(client, &entries);
            return Err(error);
        }
    }
    Ok(entries)
}

fn apply_move(client: &Graph, id: &str, folder: &str, entries: &mut Vec<Json>) -> MailResult<()> {
    let current = message_field(client, id, "id,parentFolderId")?;
    let previous = util::opt_str(&current, "parentFolderId").unwrap_or_default();
    let body = Json::object(vec![("destinationId", Json::string(folder))]);
    let path = format!("/me/messages/{}/move", util::url_encode(id));
    let reply = http::ensure_ok(client.send_json("POST", &path, &body)?, "Microsoft 365")?;
    let moved = reply.json()?;
    let new_id = util::opt_str(&moved, "id").unwrap_or_else(|| id.to_string());
    entries.push(Json::object(vec![
        ("kind", Json::string("move")),
        ("id", Json::string(&new_id)),
        ("affected", Json::string(&new_id)),
        ("previous", Json::string(previous)),
    ]));
    Ok(())
}

fn set_category(
    client: &Graph,
    ids: &[String],
    category: &str,
    remove: bool,
) -> MailResult<Vec<Json>> {
    let mut entries = Vec::new();
    for id in ids {
        if let Err(error) = apply_category(client, id, category, remove, &mut entries) {
            rollback(client, &entries);
            return Err(error);
        }
    }
    Ok(entries)
}

fn apply_category(
    client: &Graph,
    id: &str,
    category: &str,
    remove: bool,
    entries: &mut Vec<Json>,
) -> MailResult<()> {
    let current = message_field(client, id, "id,categories")?;
    let previous = util::arr_strings(&current, "categories");
    let mut next: Vec<String> = previous
        .iter()
        .filter(|item| !item.eq_ignore_ascii_case(category))
        .cloned()
        .collect();
    if !remove {
        next.push(category.to_string());
    }
    let body = Json::object(vec![("categories", util::str_array(&next))]);
    let path = format!("/me/messages/{}", util::url_encode(id));
    http::ensure_ok(client.send_json("PATCH", &path, &body)?, "Microsoft 365")?;
    entries.push(Json::object(vec![
        ("kind", Json::string("categories")),
        ("id", Json::string(id)),
        ("affected", Json::string(id)),
        ("previous", util::str_array(&previous)),
    ]));
    Ok(())
}

pub fn undo_action(service: &MailService, account: &Json, undo: &Json) -> MailResult<Vec<String>> {
    let client = Graph::client(service, account)?;
    let entries = undo
        .get("entries")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            MailError::new(
                500,
                "undo_corrupt",
                "the Microsoft undo record is missing entries",
            )
        })?;
    let mut affected = Vec::new();
    for entry in entries.iter().rev() {
        affected.push(undo_entry(&client, entry)?);
    }
    Ok(affected)
}

fn undo_entry(client: &Graph, entry: &Json) -> MailResult<String> {
    let id = util::str_field(entry, "id");
    let kind = util::str_field(entry, "kind");
    let path = format!("/me/messages/{}", util::url_encode(id));
    match kind {
        "read" => {
            let body = Json::object(vec![(
                "isRead",
                Json::from(
                    entry
                        .get("previous")
                        .and_then(Json::as_bool)
                        .unwrap_or(true),
                ),
            )]);
            http::ensure_ok(client.send_json("PATCH", &path, &body)?, "Microsoft 365")?;
            Ok(id.to_string())
        }
        "categories" => {
            let body = Json::object(vec![(
                "categories",
                util::str_array(&util::arr_strings(entry, "previous")),
            )]);
            http::ensure_ok(client.send_json("PATCH", &path, &body)?, "Microsoft 365")?;
            Ok(id.to_string())
        }
        "move" => {
            let previous = util::str_field(entry, "previous");
            let body = Json::object(vec![("destinationId", Json::string(previous))]);
            let move_path = format!("/me/messages/{}/move", util::url_encode(id));
            let reply = http::ensure_ok(
                client.send_json("POST", &move_path, &body)?,
                "Microsoft 365",
            )?;
            let doc = reply.json()?;
            Ok(util::opt_str(&doc, "id").unwrap_or_else(|| id.to_string()))
        }
        _ => Err(MailError::new(
            500,
            "undo_corrupt",
            format!("unknown Microsoft undo entry kind {kind}"),
        )),
    }
}

fn rollback(client: &Graph, entries: &[Json]) {
    for entry in entries.iter().rev() {
        let id = util::str_field(entry, "id");
        let kind = util::str_field(entry, "kind");
        let path = format!("/me/messages/{}", util::url_encode(id));
        match kind {
            "read" => {
                let body = Json::object(vec![(
                    "isRead",
                    Json::from(
                        entry
                            .get("previous")
                            .and_then(Json::as_bool)
                            .unwrap_or(true),
                    ),
                )]);
                let _ = client.send_json("PATCH", &path, &body);
            }
            "categories" => {
                let body = Json::object(vec![(
                    "categories",
                    util::str_array(&util::arr_strings(entry, "previous")),
                )]);
                let _ = client.send_json("PATCH", &path, &body);
            }
            "move" => {
                let previous = util::str_field(entry, "previous");
                if !previous.is_empty() {
                    let body = Json::object(vec![("destinationId", Json::string(previous))]);
                    let move_path = format!("/me/messages/{}/move", util::url_encode(id));
                    let _ = client.send_json("POST", &move_path, &body);
                }
            }
            _ => {}
        }
    }
}
