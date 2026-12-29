//! The agent `mail_send` tool: a policy-approved send of the exact frozen
//! draft, with ledger tracking so an unknown outcome can never resend.

use crate::json::Json;

use super::super::accounts;
use super::super::drafts::{self, DraftSnapshot};
use super::super::providers::{self, PreparedSend};
use super::super::service::MailService;
use super::super::store as mail_store;
use super::super::types::{MailError, MailResult, OutgoingMessage, SendReceipt};
use super::super::util;
use super::upsert;

const ALLOWED: &[&str] = &[
    "draft_id",
    "account_id",
    "from",
    "to",
    "cc",
    "bcc",
    "subject",
    "body_sha256",
    "attachments",
    "review",
    "summary",
    "summary_truncated",
    "payload_sha256",
    "message_id",
];

pub(super) fn tool_send(service: &MailService, run_id: &str, arguments: &Json) -> MailResult<Json> {
    util::reject_unknown(arguments, ALLOWED, "mail_send")?;
    let draft_id = util::required_text(arguments, "draft_id", "mail_send")?;
    let digest = util::required_text(arguments, "payload_sha256", "mail_send")?;
    let lock = service.send_lock(&format!("draft-send:{draft_id}"));
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    let draft = drafts::raw(service, &draft_id)?;
    ensure_sendable_state(&draft, &draft_id)?;
    let snapshot = drafts::snapshot(service, &draft)?;
    if snapshot.digest != digest {
        return Err(MailError::conflict(
            "draft_changed",
            "the draft changed after it was proposed for sending; nothing was sent",
        ));
    }
    let account = accounts::find(service, &snapshot.account_id)?;
    super::super::send::validate_account(service, &account, &snapshot)?;
    if unknown_outcome_exists(service, &snapshot)? {
        return Err(MailError::conflict(
            "send_outcome_unknown",
            "a previous send of this exact content had an unknown outcome; Hutch will not risk a duplicate send",
        ));
    }
    let outgoing = super::super::send::outgoing_for(service, &snapshot)?;
    let send_id = mail_store::new_id("send");
    append_send(
        service,
        &initial_record(&send_id, &draft_id, run_id, &snapshot),
    )?;
    let prepared = match providers::prepare_send(service, &account, &outgoing) {
        Ok(prepared) => prepared,
        Err(error) => {
            update_ledger(service, &send_id, "failed", Json::Null);
            return Err(error);
        }
    };
    update_ledger(service, &send_id, "prepared", prepared.to_json());
    update_ledger(service, &send_id, "sending", prepared.to_json());
    match providers::send_prepared(service, &account, &outgoing, &prepared) {
        Ok(receipt) => {
            mark_sent(service, &send_id, &draft_id, &outgoing, &receipt);
            Ok(sent_json(&draft_id, &outgoing, &receipt))
        }
        Err(error) => settle_tool_send(
            service, &send_id, &draft_id, &account, &outgoing, &prepared, &error,
        ),
    }
}

fn ensure_sendable_state(draft: &Json, draft_id: &str) -> MailResult<()> {
    match util::str_field(draft, "state") {
        "draft" | "failed" => Ok(()),
        "send_unknown" => Err(MailError::conflict(
            "send_outcome_unknown",
            "a previous send of this draft had an unknown outcome; Hutch will not risk a duplicate send",
        )),
        other => Err(MailError::conflict(
            "draft_locked",
            format!("draft {draft_id} is {other} and cannot be sent"),
        )),
    }
}

fn initial_record(send_id: &str, draft_id: &str, run_id: &str, snapshot: &DraftSnapshot) -> Json {
    let now = crate::time::now_rfc3339();
    Json::object(vec![
        ("send_id", Json::string(send_id)),
        ("draft_id", Json::string(draft_id)),
        ("account_id", Json::string(&snapshot.account_id)),
        ("approval_id", Json::string("")),
        ("run_id", Json::string(run_id)),
        ("tool_call_id", Json::string("")),
        ("state", Json::string("preparing")),
        ("snapshot_digest", Json::string(&snapshot.digest)),
        ("snapshot", snapshot.to_json()),
        ("prepared", Json::Null),
        ("created_at", Json::string(&now)),
        ("updated_at", Json::string(&now)),
        ("provider_message_id", Json::Null),
        ("provider_thread_id", Json::Null),
        ("error", Json::Null),
    ])
}

fn unknown_outcome_exists(service: &MailService, snapshot: &DraftSnapshot) -> MailResult<bool> {
    let (sends, _) = mail_store::load_list(&service.app_data, "sends.json")?;
    Ok(sends.iter().any(|send| {
        matches!(util::str_field(send, "state"), "unknown" | "sending")
            && util::str_field(send, "snapshot_digest") == snapshot.digest
            && util::str_field(send, "account_id") == snapshot.account_id
    }))
}

fn append_send(service: &MailService, record: &Json) -> MailResult<()> {
    let _guard = service.lock_store();
    let (mut sends, _) = mail_store::load_list(&service.app_data, "sends.json")?;
    sends.push(record.clone());
    mail_store::save_list(&service.app_data, "sends.json", "sends", &sends, Vec::new())
}

fn update_ledger(service: &MailService, send_id: &str, state: &str, prepared: Json) -> Json {
    let _guard = service.lock_store();
    let Ok((mut sends, _)) = mail_store::load_list(&service.app_data, "sends.json") else {
        return Json::Null;
    };
    let Some(slot) = mail_store::find_item_mut(&mut sends, "send_id", send_id) else {
        return Json::Null;
    };
    let mut fields = match slot.clone() {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    upsert(&mut fields, "state", Json::string(state));
    if !matches!(prepared, Json::Null) {
        upsert(&mut fields, "prepared", prepared);
    }
    upsert(
        &mut fields,
        "updated_at",
        Json::string(crate::time::now_rfc3339()),
    );
    *slot = Json::Object(fields);
    let updated = slot.clone();
    let _ = mail_store::save_list(&service.app_data, "sends.json", "sends", &sends, Vec::new());
    updated
}

fn mark_sent(
    service: &MailService,
    send_id: &str,
    draft_id: &str,
    outgoing: &OutgoingMessage,
    receipt: &SendReceipt,
) {
    record_ledger_sent(service, send_id, receipt);
    let now = crate::time::now_rfc3339();
    let _ = drafts::update_state(service, draft_id, |draft| {
        drafts::validate_set(draft, "state", Json::string("sent"));
        drafts::validate_set(
            draft,
            "last_send",
            Json::object(vec![
                ("state", Json::string("sent")),
                ("message_id", Json::string(&outgoing.message_id)),
                (
                    "provider_message_id",
                    Json::string(&receipt.provider_message_id),
                ),
                (
                    "provider_thread_id",
                    Json::from(receipt.provider_thread_id.clone()),
                ),
                ("completed_at", Json::string(&now)),
            ]),
        );
    });
}

fn record_ledger_sent(service: &MailService, send_id: &str, receipt: &SendReceipt) {
    let _guard = service.lock_store();
    let Ok((mut sends, _)) = mail_store::load_list(&service.app_data, "sends.json") else {
        return;
    };
    if let Some(Json::Object(fields)) = mail_store::find_item_mut(&mut sends, "send_id", send_id) {
        upsert(fields, "state", Json::string("sent"));
        upsert(
            fields,
            "provider_message_id",
            Json::string(&receipt.provider_message_id),
        );
        upsert(
            fields,
            "provider_thread_id",
            Json::from(receipt.provider_thread_id.clone()),
        );
        upsert(
            fields,
            "updated_at",
            Json::string(crate::time::now_rfc3339()),
        );
    }
    let _ = mail_store::save_list(&service.app_data, "sends.json", "sends", &sends, Vec::new());
}

fn sent_json(draft_id: &str, outgoing: &OutgoingMessage, receipt: &SendReceipt) -> Json {
    Json::object(vec![
        ("sent", Json::from(true)),
        ("draft_id", Json::string(draft_id)),
        ("message_id", Json::string(&outgoing.message_id)),
        (
            "provider_message_id",
            Json::string(&receipt.provider_message_id),
        ),
        (
            "provider_thread_id",
            Json::from(receipt.provider_thread_id.clone()),
        ),
    ])
}

fn settle_tool_send(
    service: &MailService,
    send_id: &str,
    draft_id: &str,
    account: &Json,
    outgoing: &OutgoingMessage,
    prepared: &PreparedSend,
    error: &MailError,
) -> MailResult<Json> {
    match providers::reconcile_sent(service, account, &outgoing.message_id, prepared) {
        Ok(Some(receipt)) => {
            mark_sent(service, send_id, draft_id, outgoing, &receipt);
            Ok(sent_json(draft_id, outgoing, &receipt))
        }
        Ok(None) if super::super::send::definite_failure(&error.code) => {
            update_ledger(service, send_id, "failed", Json::Null);
            let _ = drafts::set_state(service, draft_id, "failed", None);
            Err(error.clone())
        }
        Ok(None) => {
            let uncertain = unknown_error(error, None);
            update_ledger(service, send_id, "unknown", Json::Null);
            let _ = drafts::set_state(service, draft_id, "send_unknown", None);
            Err(uncertain)
        }
        Err(_) if super::super::send::definite_failure(&error.code) => {
            update_ledger(service, send_id, "failed", Json::Null);
            let _ = drafts::set_state(service, draft_id, "failed", None);
            Err(error.clone())
        }
        Err(reconcile) => {
            let uncertain = unknown_error(error, Some(&reconcile.message));
            update_ledger(service, send_id, "unknown", Json::Null);
            let _ = drafts::set_state(service, draft_id, "send_unknown", None);
            Err(uncertain)
        }
    }
}

fn unknown_error(error: &MailError, reconcile: Option<&str>) -> MailError {
    let suffix = reconcile
        .map(|message| format!("; the sent-folder check also failed: {message}"))
        .unwrap_or_default();
    MailError::new(
        409,
        "send_outcome_unknown",
        format!(
            "{}; the send outcome is unknown, so Hutch will not resend it automatically{suffix}",
            error.message
        ),
    )
}
