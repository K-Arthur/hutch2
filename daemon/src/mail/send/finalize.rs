//! Terminal send states: sent, denied, failed and unknown, with receipts.

use crate::json::Json;
use crate::store::TerminalState;

use super::super::drafts::{self};
use super::super::service::MailService;
use super::super::types::{MailError, MailResult, OutgoingMessage, SendReceipt};
use super::super::util;
use super::record::{append_receipt, emit_send, end_run, update_send};

pub(crate) fn finalize_sent(
    service: &MailService,
    send: &Json,
    outgoing: &OutgoingMessage,
    receipt: &SendReceipt,
) -> MailResult<()> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let draft_id = util::str_field(send, "draft_id").to_string();
    let run_id = util::str_field(send, "run_id").to_string();
    let tool_call_id = util::str_field(send, "tool_call_id").to_string();
    let now = crate::time::now_rfc3339();
    let output = sent_output(send, outgoing, receipt);
    let updated = update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("sent"));
        drafts::validate_set(record, "error", Json::Null);
        drafts::validate_set(
            record,
            "provider_message_id",
            Json::string(&receipt.provider_message_id),
        );
        drafts::validate_set(
            record,
            "provider_thread_id",
            Json::from(receipt.provider_thread_id.clone()),
        );
        drafts::validate_set(record, "updated_at", Json::string(&now));
    })?;
    mark_sent_draft(service, &approval_id, &draft_id, outgoing, receipt, &now)?;
    append_receipt(
        service,
        &run_id,
        &tool_call_id,
        &approval_id,
        &output,
        "executed",
        "execution",
        false,
        &now,
    )?;
    let _ = end_run(service, &run_id, TerminalState::Completed, "email sent");
    emit_send(service, &updated);
    Ok(())
}

fn sent_output(send: &Json, outgoing: &OutgoingMessage, receipt: &SendReceipt) -> String {
    let thread = receipt
        .provider_thread_id
        .as_deref()
        .map(|thread| format!(" (thread {thread})"))
        .unwrap_or_default();
    format!(
        "sent message {} via {}{}",
        outgoing.message_id,
        util::str_field(send, "account_id"),
        thread
    )
}

fn mark_sent_draft(
    service: &MailService,
    approval_id: &str,
    draft_id: &str,
    outgoing: &OutgoingMessage,
    receipt: &SendReceipt,
    now: &str,
) -> MailResult<()> {
    drafts::update_state(service, draft_id, |draft| {
        drafts::validate_set(draft, "state", Json::string("sent"));
        drafts::validate_set(
            draft,
            "last_send",
            Json::object(vec![
                ("approval_id", Json::string(approval_id)),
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
                ("completed_at", Json::string(now)),
            ]),
        );
    })
}

pub(crate) fn finalize_denied(
    service: &MailService,
    send: &Json,
    terminal: &str,
    reason: &str,
) -> MailResult<()> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let draft_id = util::str_field(send, "draft_id").to_string();
    let run_id = util::str_field(send, "run_id").to_string();
    let tool_call_id = util::str_field(send, "tool_call_id").to_string();
    let now = crate::time::now_rfc3339();
    let updated = update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string(terminal));
        drafts::validate_set(record, "updated_at", Json::string(&now));
    })?;
    drafts::update_state(service, &draft_id, |draft| {
        drafts::validate_set(draft, "state", Json::string("draft"));
        drafts::validate_set(
            draft,
            "last_send",
            Json::object(vec![
                ("approval_id", Json::string(&approval_id)),
                ("state", Json::string(terminal)),
                ("reason", Json::string(reason)),
                ("completed_at", Json::string(&now)),
            ]),
        );
    })?;
    append_receipt(
        service,
        &run_id,
        &tool_call_id,
        &approval_id,
        reason,
        "denied",
        "denial",
        false,
        &now,
    )?;
    let _ = end_run(service, &run_id, TerminalState::Cancelled, reason);
    emit_send(service, &updated);
    Ok(())
}

pub(crate) fn finalize_failed(
    service: &MailService,
    send: &Json,
    error: &MailError,
) -> MailResult<()> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let draft_id = util::str_field(send, "draft_id").to_string();
    let run_id = util::str_field(send, "run_id").to_string();
    let tool_call_id = util::str_field(send, "tool_call_id").to_string();
    let now = crate::time::now_rfc3339();
    let message = service.scrub_text(&error.message);
    let error_json = Json::object(vec![
        ("code", Json::string(&error.code)),
        ("message", Json::string(&message)),
        ("retryable", Json::from(error.retryable)),
    ]);
    let updated = update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("failed"));
        drafts::validate_set(record, "error", error_json.clone());
        drafts::validate_set(record, "updated_at", Json::string(&now));
    })?;
    drafts::update_state(service, &draft_id, |draft| {
        drafts::validate_set(draft, "state", Json::string("failed"));
        drafts::validate_set(
            draft,
            "last_send",
            Json::object(vec![
                ("approval_id", Json::string(&approval_id)),
                ("state", Json::string("failed")),
                ("error", error_json.clone()),
                ("completed_at", Json::string(&now)),
            ]),
        );
    })?;
    append_receipt(
        service,
        &run_id,
        &tool_call_id,
        &approval_id,
        &format!("send failed ({}): {message}", error.code),
        "failed",
        "execution",
        true,
        &now,
    )?;
    let _ = end_run(service, &run_id, TerminalState::Failed, "email send failed");
    emit_send(service, &updated);
    Ok(())
}

pub(crate) fn finalize_unknown(
    service: &MailService,
    send: &Json,
    error: &MailError,
) -> MailResult<()> {
    let approval_id = util::str_field(send, "approval_id").to_string();
    let draft_id = util::str_field(send, "draft_id").to_string();
    let run_id = util::str_field(send, "run_id").to_string();
    let tool_call_id = util::str_field(send, "tool_call_id").to_string();
    let now = crate::time::now_rfc3339();
    let message = format!(
        "{}; the send outcome is unknown, so Hutch refuses to resend it automatically",
        service.scrub_text(&error.message)
    );
    let error_json = Json::object(vec![
        ("code", Json::string("send_outcome_unknown")),
        ("message", Json::string(&message)),
        ("retryable", Json::from(false)),
    ]);
    let updated = update_send(service, &approval_id, |record| {
        drafts::validate_set(record, "state", Json::string("unknown"));
        drafts::validate_set(record, "error", error_json.clone());
        drafts::validate_set(record, "updated_at", Json::string(&now));
    })?;
    drafts::update_state(service, &draft_id, |draft| {
        drafts::validate_set(draft, "state", Json::string("send_unknown"));
        drafts::validate_set(
            draft,
            "last_send",
            Json::object(vec![
                ("approval_id", Json::string(&approval_id)),
                ("state", Json::string("send_unknown")),
                ("error", error_json.clone()),
                ("completed_at", Json::string(&now)),
            ]),
        );
    })?;
    append_receipt(
        service,
        &run_id,
        &tool_call_id,
        &approval_id,
        &message,
        "failed",
        "execution",
        true,
        &now,
    )?;
    let _ = end_run(
        service,
        &run_id,
        TerminalState::Failed,
        "email send outcome unknown",
    );
    emit_send(service, &updated);
    Ok(())
}

pub(crate) fn definite_failure(code: &str) -> bool {
    matches!(
        code,
        "auth_expired"
            | "account_expired"
            | "permission_denied"
            | "oauth_denied"
            | "oauth_app_missing"
            | "smtp_auth_failed"
            | "imap_auth_failed"
            | "provider_rejected"
            | "rate_limited"
            | "capability_unsupported"
            | "send_as_not_allowed"
            | "draft_changed"
            | "attachment_changed"
            | "invalid_request"
            | "credential_missing"
    )
}
