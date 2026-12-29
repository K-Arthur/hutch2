//! Approval decision handling, reconciliation and account cancellation.

use std::sync::Arc;

use crate::json::Json;
use crate::policy::{Approval, ApprovalState};
use crate::store::TerminalState;

use super::super::drafts::{self, DraftSnapshot};
use super::super::service::MailService;
use super::super::types::{MailError, MailResult};
use super::super::util;
use super::execute;
use super::finalize::{finalize_denied, finalize_failed};
use super::park::validate_send_account;
use super::record::{approval_of, emit_send, end_run, find_send, load_sends, save_sends};

pub fn reconcile(service: &MailService) -> MailResult<()> {
    reconcile_inner(service, false)
}

fn reconcile_inner(service: &MailService, include_in_flight: bool) -> MailResult<()> {
    let sends = load_sends(service)?;
    for send in sends {
        let state = util::str_field(&send, "state");
        let tracked = matches!(state, "awaiting_approval" | "approved")
            || (include_in_flight && matches!(state, "preparing" | "prepared" | "sending"));
        if !tracked {
            continue;
        }
        let approval_id = util::str_field(&send, "approval_id").to_string();
        if approval_id.is_empty() {
            continue;
        }
        let approval = service
            .gate
            .approval(&approval_id)
            .map_err(|error| MailError::new(503, "policy_unavailable", error))?;
        if let Some(approval) = approval
            && approval.state != ApprovalState::Pending
        {
            let _ = process_approval(service, &approval_id);
        }
    }
    Ok(())
}
pub fn process_approval(service: &MailService, approval_id: &str) -> MailResult<String> {
    let lock = service.send_lock(approval_id);
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    let sends = load_sends(service)?;
    let Some(send) = find_send(&sends, approval_id).cloned() else {
        return Err(MailError::not_found(
            "send_not_found",
            "no mail send is bound to this approval",
        ));
    };
    let state = util::str_field(&send, "state").to_string();
    if matches!(
        state.as_str(),
        "sent" | "denied" | "expired" | "withdrawn" | "cancelled" | "failed" | "unknown"
    ) {
        return Ok(state);
    }
    let approval = approval_of(service, approval_id)?;
    match approval.state {
        ApprovalState::Pending => Ok(state),
        ApprovalState::Denied => {
            finalize_denied(service, &send, "denied", "the user denied the send")?;
            Ok("denied".to_string())
        }
        ApprovalState::Expired => {
            finalize_denied(
                service,
                &send,
                "expired",
                "the approval expired; nothing was sent",
            )?;
            Ok("expired".to_string())
        }
        ApprovalState::Withdrawn => {
            finalize_denied(
                service,
                &send,
                "withdrawn",
                "the approval was withdrawn; nothing was sent",
            )?;
            Ok("withdrawn".to_string())
        }
        ApprovalState::Approved => {
            if approval.decision.as_deref() != Some("approve_once") {
                finalize_failed(
                    service,
                    &send,
                    &MailError::conflict(
                        "approval_not_allow_once",
                        "mail sends require an exact approve_once decision",
                    ),
                )?;
                return Ok("failed".to_string());
            }
            execute::execute(service, &send, &approval).map(|result| result.to_string())
        }
    }
}

/// Cancel every queued send for an account when it is disconnected.
pub fn cancel_account(service: &MailService, account_id: &str) -> usize {
    let Ok(mut sends) = load_sends(service) else {
        return 0;
    };
    let mut cancelled = 0;
    for send in sends.iter_mut() {
        if util::str_field(send, "account_id") != account_id {
            continue;
        }
        let state = util::str_field(send, "state").to_string();
        if !matches!(
            state.as_str(),
            "awaiting_approval" | "approved" | "preparing" | "prepared"
        ) {
            continue;
        }
        let run_id = util::str_field(send, "run_id").to_string();
        let _ = service
            .gate
            .withdraw_run(&run_id, "mail account disconnected");
        drafts::validate_set(send, "state", Json::string("cancelled"));
        drafts::validate_set(send, "updated_at", Json::string(crate::time::now_rfc3339()));
        let draft_id = util::str_field(send, "draft_id").to_string();
        let _ = drafts::update_state(service, &draft_id, |draft| {
            drafts::validate_set(draft, "state", Json::string("draft"));
            drafts::validate_set(
                draft,
                "last_send",
                Json::object(vec![
                    ("state", Json::string("cancelled")),
                    ("reason", Json::string("account disconnected")),
                ]),
            );
        });
        let _ = end_run(
            service,
            &run_id,
            TerminalState::Cancelled,
            "mail account disconnected",
        );
        emit_send(service, send);
        cancelled += 1;
    }
    if cancelled > 0 {
        let _ = save_sends(service, &sends);
    }
    cancelled
}

/// Resume reconciliation once when the daemon starts (best effort).
pub fn resume(service: &MailService) {
    if let Err(error) = reconcile_inner(service, true) {
        eprintln!(
            "hutch mail: cannot reconcile pending sends: {}",
            error.message
        );
    }
}

/// Tool bridge wrapper: validate the sending account for a frozen snapshot.
pub(crate) fn validate_account(
    service: &MailService,
    account: &Json,
    snapshot: &DraftSnapshot,
) -> MailResult<()> {
    validate_send_account(service, account, snapshot)
}

/// Tool bridge wrapper: build the provider message from a frozen snapshot.
pub(crate) fn outgoing_for(
    service: &MailService,
    snapshot: &DraftSnapshot,
) -> MailResult<crate::mail::types::OutgoingMessage> {
    execute::outgoing_message(service, snapshot)
}
pub fn on_approval_decided(service: Arc<MailService>, approval: &Approval) {
    if approval.action_tool != "mail.send" {
        return;
    }
    let approval_id = approval.id.clone();
    let _ = std::thread::Builder::new()
        .name("mail-send".to_string())
        .spawn(move || {
            if let Err(error) = super::process_approval(&service, &approval_id) {
                eprintln!(
                    "hutch mail: approval {} could not complete: {}",
                    approval_id, error.message
                );
            }
        });
}
