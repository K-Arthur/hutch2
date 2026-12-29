//! Local email drafts: compose/reply/follow-up state, attachments copied
//! into the Hutch app-data store, and the immutable snapshot bound to a send
//! approval.

mod snapshot;
mod validate;

use crate::json::Json;

use super::service::MailService;
use super::store;
use super::types::{MailError, MailResult};
use super::util;

pub use snapshot::{
    DraftSnapshot, draft_digest, load_attachment_bytes_at, new_record, review_summary, review_text,
    set as validate_set, snapshot_at,
};
pub use validate::{ParsedInput, cap_enabled, parse_input};

pub fn list(service: &MailService) -> MailResult<Json> {
    let (drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    Ok(Json::object(vec![(
        "drafts",
        Json::Array(drafts.iter().map(view).collect()),
    )]))
}

pub fn get(service: &MailService, draft_id: &str) -> MailResult<Json> {
    let (drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    store::find_item(&drafts, "id", draft_id)
        .map(view)
        .ok_or_else(|| draft_not_found(draft_id))
}

pub fn raw(service: &MailService, draft_id: &str) -> MailResult<Json> {
    let (drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    store::find_item(&drafts, "id", draft_id)
        .cloned()
        .ok_or_else(|| draft_not_found(draft_id))
}

pub fn create(service: &MailService, body: &Json) -> MailResult<Json> {
    let draft_id = store::new_id("draft");
    let account = resolve_account(service, body)?;
    let input = parse_input(service, &draft_id, &account, body, None)?;
    let now = crate::time::now_rfc3339();
    let record = new_record(&draft_id, &account, &input, &now);
    let _guard = service.lock_store();
    let (mut drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    drafts.push(record.clone());
    store::save_list(
        &service.app_data,
        "drafts.json",
        "drafts",
        &drafts,
        Vec::new(),
    )?;
    drop(_guard);
    service.emit(
        "mail.draft.updated",
        Json::object(vec![
            ("draft_id", Json::string(&draft_id)),
            ("state", Json::string("draft")),
        ]),
    );
    Ok(view(&record))
}

pub fn patch(service: &MailService, draft_id: &str, body: &Json) -> MailResult<Json> {
    let current = raw(service, draft_id)?;
    let state = current
        .get("state")
        .and_then(Json::as_str)
        .unwrap_or("draft");
    if !matches!(state, "draft" | "failed") {
        return Err(MailError::conflict(
            "draft_locked",
            format!("draft {draft_id} is {state} and cannot be edited; create a new draft"),
        ));
    }
    let account = super::accounts::find(service, util::str_field(&current, "account_id"))?;
    let input = parse_input(service, draft_id, &account, body, Some(&current))?;
    let now = crate::time::now_rfc3339();
    let updated = snapshot::apply_patch(&current, &input, &now);
    let _guard = service.lock_store();
    let (mut drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    let Some(slot) = store::find_item_mut(&mut drafts, "id", draft_id) else {
        return Err(draft_not_found(draft_id));
    };
    *slot = updated.clone();
    store::save_list(
        &service.app_data,
        "drafts.json",
        "drafts",
        &drafts,
        Vec::new(),
    )?;
    drop(_guard);
    service.emit(
        "mail.draft.updated",
        Json::object(vec![
            ("draft_id", Json::string(draft_id)),
            (
                "state",
                Json::string(
                    updated
                        .get("state")
                        .and_then(Json::as_str)
                        .unwrap_or("draft"),
                ),
            ),
        ]),
    );
    Ok(view(&updated))
}

pub fn update_state(
    service: &MailService,
    draft_id: &str,
    change: impl FnOnce(&mut Json),
) -> MailResult<()> {
    let _guard = service.lock_store();
    let (mut drafts, _) = store::load_list(&service.app_data, "drafts.json")?;
    let Some(slot) = store::find_item_mut(&mut drafts, "id", draft_id) else {
        return Err(draft_not_found(draft_id));
    };
    change(slot);
    validate_set(slot, "updated_at", Json::string(crate::time::now_rfc3339()));
    store::save_list(
        &service.app_data,
        "drafts.json",
        "drafts",
        &drafts,
        Vec::new(),
    )
}

fn resolve_account(service: &MailService, body: &Json) -> MailResult<Json> {
    match util::optional_text(body, "account_id", "draft")? {
        Some(id) => super::accounts::find(service, &id),
        None => super::accounts::default_account(service),
    }
}

pub fn snapshot(service: &MailService, draft: &Json) -> MailResult<DraftSnapshot> {
    snapshot_at(&service.app_data, draft)
}

pub fn load_attachment_bytes(service: &MailService, item: &Json) -> MailResult<Vec<u8>> {
    load_attachment_bytes_at(&service.app_data, item)
}

/// Public draft view: attachment bytes/paths are internal; only metadata and a
/// digest plus the approval/send state are returned.
pub fn view(draft: &Json) -> Json {
    let mut view = draft.clone();
    if let Some(Json::Array(items)) = view.get_mut("attachments") {
        for item in items.iter_mut() {
            if let Json::Object(entries) = item {
                entries.retain(|(key, _)| key != "stored_name");
            }
        }
    }
    let _ = draft;
    view
}

pub fn set_state(
    service: &MailService,
    draft_id: &str,
    state: &str,
    approval_id: Option<&str>,
) -> MailResult<()> {
    update_state(service, draft_id, |draft| {
        validate_set(draft, "state", Json::string(state));
        validate_set(
            draft,
            "approval_id",
            Json::from(approval_id.map(str::to_string)),
        );
    })
}

pub fn set_last_send(service: &MailService, draft_id: &str, last_send: Json) -> MailResult<()> {
    update_state(service, draft_id, |draft| {
        validate_set(draft, "last_send", last_send);
    })
}

fn draft_not_found(draft_id: &str) -> MailError {
    MailError::not_found(
        "draft_not_found",
        format!("email draft {draft_id} does not exist"),
    )
}
