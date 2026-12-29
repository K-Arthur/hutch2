//! Execute an approved mail send once: freeze, prepare, persist, send.

use crate::json::Json;
use crate::policy::Approval;

use super::super::accounts;
use super::super::drafts;
use super::super::drafts::DraftSnapshot;
use super::super::providers::{self, PreparedSend};
use super::super::service::MailService;
use super::super::types::{MailError, MailResult, OutgoingAttachment, OutgoingMessage};
use super::super::util;
use super::finalize::{definite_failure, finalize_failed, finalize_sent, finalize_unknown};
use super::park::validate_send_account;
use super::record::update_send;

pub fn execute(service: &MailService, send: &Json, _approval: &Approval) -> MailResult<String> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let state = util::str_field(send, "state");
    if state == "sending" {
        return reconcile_after_crash(service, send);
    }
    let snapshot = DraftSnapshot::from_json(send.get("snapshot").unwrap_or(&Json::Null));
    verify_snapshot(service, send, &snapshot)?;
    let account = accounts::find(service, &snapshot.account_id)?;
    validate_send_account(service, &account, &snapshot)?;
    if state == "prepared" {
        let prepared = PreparedSend::from_json(send.get("prepared").unwrap_or(&Json::Null));
        return send_from_prepared(service, send, &snapshot, &prepared);
    }
    update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("preparing"));
    })?;
    let outgoing = outgoing_message(service, &snapshot)?;
    let prepared = match providers::prepare_send(service, &account, &outgoing) {
        Ok(prepared) => prepared,
        Err(error) => {
            finalize_failed(service, send, &error)?;
            return Ok("failed".to_string());
        }
    };
    update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("prepared"));
        drafts::validate_set(record, "prepared", prepared.to_json());
    })?;
    send_from_prepared(service, send, &snapshot, &prepared)
}

fn verify_snapshot(service: &MailService, send: &Json, snapshot: &DraftSnapshot) -> MailResult<()> {
    let expected = util::str_field(send, "snapshot_digest");
    if expected != snapshot.digest || snapshot.digest.is_empty() {
        let error = MailError::conflict(
            "draft_changed",
            "the draft no longer matches the snapshot approved for sending",
        );
        finalize_failed(service, send, &error)?;
        return Err(error);
    }
    let current = drafts::raw(service, &snapshot.draft_id)?;
    let approval_id = util::str_field(send, "approval_id");
    let waiting = util::str_field(&current, "state") == "pending_approval"
        && util::str_field(&current, "approval_id") == approval_id;
    let current = drafts::snapshot(service, &current)?;
    if !waiting || current.digest != snapshot.digest {
        let error = MailError::conflict(
            "draft_changed",
            "the draft is no longer waiting for this approval or changed; nothing was sent",
        );
        finalize_failed(service, send, &error)?;
        return Err(error);
    }
    Ok(())
}

pub(super) fn outgoing_message(
    service: &MailService,
    snapshot: &DraftSnapshot,
) -> MailResult<OutgoingMessage> {
    let attachments = snapshot
        .attachments
        .iter()
        .map(|item| {
            let data = drafts::load_attachment_bytes(service, item)?;
            Ok(OutgoingAttachment {
                name: util::str_field(item, "name").to_string(),
                content_type: util::str_field(item, "content_type").to_string(),
                data,
            })
        })
        .collect::<MailResult<Vec<_>>>()?;
    Ok(OutgoingMessage {
        from: snapshot.from.clone(),
        to: snapshot.to.clone(),
        cc: snapshot.cc.clone(),
        bcc: snapshot.bcc.clone(),
        subject: snapshot.subject.clone(),
        body: snapshot.body.clone(),
        attachments,
        message_id: snapshot.message_id.clone(),
        in_reply_to: snapshot.in_reply_to.clone(),
        references: snapshot.references.clone(),
        reply_to_provider_id: None,
    })
}

fn send_from_prepared(
    service: &MailService,
    send: &Json,
    snapshot: &DraftSnapshot,
    prepared: &PreparedSend,
) -> MailResult<String> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let account = accounts::find(service, &snapshot.account_id)?;
    let outgoing = outgoing_message(service, snapshot)?;
    update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("sending"));
    })?;
    match providers::send_prepared(service, &account, &outgoing, prepared) {
        Ok(receipt) => {
            finalize_sent(service, send, &outgoing, &receipt)?;
            Ok("sent".to_string())
        }
        Err(error) => settle_error(service, send, &account, &outgoing, prepared, &error),
    }
}

fn settle_error(
    service: &MailService,
    send: &Json,
    account: &Json,
    outgoing: &OutgoingMessage,
    prepared: &PreparedSend,
    error: &MailError,
) -> MailResult<String> {
    match providers::reconcile_sent(service, account, &outgoing.message_id, prepared) {
        Ok(Some(receipt)) => {
            finalize_sent(service, send, outgoing, &receipt)?;
            Ok("sent".to_string())
        }
        Ok(None) if definite_failure(&error.code) => {
            finalize_failed(service, send, error)?;
            Ok("failed".to_string())
        }
        Ok(None) => {
            finalize_unknown(service, send, error)?;
            Ok("unknown".to_string())
        }
        Err(reconcile) if definite_failure(&error.code) => {
            finalize_failed(service, send, error)?;
            let _ = reconcile;
            Ok("failed".to_string())
        }
        Err(reconcile) => {
            let merged = MailError::new(
                409,
                "send_uncertain",
                format!(
                    "{}; the sent-folder check also failed: {}",
                    error.message, reconcile.message
                ),
            );
            finalize_unknown(service, send, &merged)?;
            Ok("unknown".to_string())
        }
    }
}

fn reconcile_after_crash(service: &MailService, send: &Json) -> MailResult<String> {
    let snapshot = DraftSnapshot::from_json(send.get("snapshot").unwrap_or(&Json::Null));
    let account = accounts::find(service, &snapshot.account_id)?;
    let outgoing = outgoing_message(service, &snapshot)?;
    let prepared = PreparedSend::from_json(send.get("prepared").unwrap_or(&Json::Null));
    match providers::reconcile_sent(service, &account, &outgoing.message_id, &prepared) {
        Ok(Some(receipt)) => {
            finalize_sent(service, send, &outgoing, &receipt)?;
            Ok("sent".to_string())
        }
        Ok(None) => {
            let error = MailError::new(
                409,
                "send_uncertain",
                "the daemon stopped during the send and the provider could not confirm it; Hutch will not resend automatically",
            );
            finalize_unknown(service, send, &error)?;
            Ok("unknown".to_string())
        }
        Err(error) => {
            finalize_unknown(service, send, &error)?;
            Ok("unknown".to_string())
        }
    }
}
