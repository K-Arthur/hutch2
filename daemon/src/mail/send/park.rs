//! Parking a direct mail send behind the policy gate with a frozen snapshot.

use crate::json::Json;
use crate::policy::GateOutcome;
use crate::store::{EventType, RecordDraft, RunStart, Source, TerminalState, payload};
use hutch_policy::{Action, ActionClass, Attachment, Target, TargetKind};

use super::super::accounts;
use super::super::drafts::{self, DraftSnapshot};
use super::super::profile;
use super::super::service::MailService;
use super::super::store as mail_store;
use super::super::types::MailError;
use super::super::types::MailResult;
use super::super::util;
use super::lifecycle::reconcile;
use super::record::{emit_send, end_run, load_sends, pending_response, save_sends};

pub fn request_send(
    service: &MailService,
    draft_id: &str,
    idempotency_key: Option<&str>,
) -> MailResult<Json> {
    if let Some(cached) = service.replay_idempotent(idempotency_key) {
        return Ok(cached);
    }
    let lock = service.send_lock(&format!("draft-send:{draft_id}"));
    let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(cached) = service.replay_idempotent(idempotency_key) {
        return Ok(cached);
    }
    reconcile(service)?;
    let draft = drafts::raw(service, draft_id)?;
    let state = util::str_field(&draft, "state");
    match state {
        "pending_approval" | "sent" | "sending" => {
            return pending_response(service, &draft);
        }
        "send_unknown" => {
            return Err(MailError::conflict(
                "send_outcome_unknown",
                "the last send outcome could not be confirmed; Hutch will not risk a duplicate send. Create a new draft to send again.",
            ));
        }
        "draft" | "failed" => {}
        other => {
            return Err(MailError::conflict(
                "draft_locked",
                format!("draft {draft_id} is {other} and cannot be sent"),
            ));
        }
    }
    let snapshot = drafts::snapshot(service, &draft)?;
    let approval_response = park_send(service, &draft, &snapshot)?;
    if let Some(key) = idempotency_key {
        service.remember_idempotent(Some(key), &approval_response);
    }
    Ok(approval_response)
}

struct ParkedSend {
    approval: crate::policy::Approval,
    run_id: String,
    tool_call_id: String,
    review: String,
    summary: String,
    summary_truncated: bool,
    now: String,
}

fn park_send(service: &MailService, _draft: &Json, snapshot: &DraftSnapshot) -> MailResult<Json> {
    let account = accounts::find(service, &snapshot.account_id)?;
    validate_send_account(service, &account, snapshot)?;
    let provider = profile::resolve_account_provider(&account).ok_or_else(|| {
        MailError::new(500, "account_provider_missing", "account has no provider")
    })?;
    let review = drafts::review_text(snapshot, provider.label());
    let (summary, summary_truncated) = drafts::review_summary(snapshot);
    let parked = park_policy(service, snapshot, &review, summary, summary_truncated)?;
    let record = persist_parked(service, snapshot, &parked)?;
    parked_response(service, snapshot, &parked, &record)
}

fn park_policy(
    service: &MailService,
    snapshot: &DraftSnapshot,
    review: &str,
    summary: String,
    summary_truncated: bool,
) -> MailResult<ParkedSend> {
    let run_id = mail_store::new_id("mail-send");
    let tool_call_id = mail_store::new_id("mail-send-call");
    let now = crate::time::now_rfc3339();
    start_run(service, &run_id, snapshot, &now)?;
    append_proposal(service, &run_id, &tool_call_id, snapshot, &now)?;
    let provider =
        profile::resolve_account_provider(&accounts::find(service, &snapshot.account_id)?)
            .unwrap_or(super::super::types::ProviderKind::ImapSmtp);
    let action = send_action(snapshot, review, provider.label());
    let proposal = crate::policy::direct::DirectProposal {
        summary: summary.clone(),
        summary_truncated,
        source_approval_id: draft_id_of(snapshot),
        correlated_tool_call_id: Some(tool_call_id.clone()),
        command: Some(review.to_string()),
    };
    let outcome = service
        .gate
        .evaluate_direct_action(&run_id, action, &proposal)
        .map_err(|error| MailError::new(503, "policy_unavailable", error))?;
    let approval = match outcome {
        GateOutcome::Parked { approval, .. } => *approval,
        GateOutcome::Immediate(decision) => {
            let _ = end_run(
                service,
                &run_id,
                TerminalState::Failed,
                "policy did not park the send",
            );
            return Err(MailError::conflict(
                "approval_required",
                format!(
                    "policy did not park the email send ({}); nothing was sent",
                    decision.reason_code.as_str()
                ),
            ));
        }
    };
    Ok(ParkedSend {
        approval,
        run_id,
        tool_call_id,
        review: review.to_string(),
        summary,
        summary_truncated,
        now,
    })
}

fn persist_parked(
    service: &MailService,
    snapshot: &DraftSnapshot,
    parked: &ParkedSend,
) -> MailResult<Json> {
    let approval_id = parked.approval.id.as_str();
    let record = Json::object(vec![
        ("send_id", Json::string(mail_store::new_id("send"))),
        ("draft_id", Json::string(&snapshot.draft_id)),
        ("account_id", Json::string(&snapshot.account_id)),
        ("approval_id", Json::string(approval_id)),
        ("run_id", Json::string(&parked.run_id)),
        ("tool_call_id", Json::string(&parked.tool_call_id)),
        ("state", Json::string("awaiting_approval")),
        ("snapshot_digest", Json::string(&snapshot.digest)),
        ("snapshot", snapshot.to_json()),
        ("prepared", Json::Null),
        ("started_at", Json::string(&parked.now)),
        ("created_at", Json::string(&parked.now)),
        ("updated_at", Json::string(&parked.now)),
        ("provider_message_id", Json::Null),
        ("provider_thread_id", Json::Null),
        ("error", Json::Null),
    ]);
    let _guard = service.lock_store();
    let mut sends = load_sends(service)?;
    sends.push(record.clone());
    save_sends(service, &sends)?;
    drop(_guard);
    drafts::set_state(
        service,
        &snapshot.draft_id,
        "pending_approval",
        Some(approval_id),
    )?;
    drafts::set_last_send(
        service,
        &snapshot.draft_id,
        Json::object(vec![
            ("approval_id", Json::string(approval_id)),
            ("state", Json::string("pending_approval")),
            ("requested_at", Json::string(&parked.now)),
            ("payload_sha256", Json::string(&snapshot.digest)),
        ]),
    )?;
    emit_send(service, &record);
    Ok(record)
}

fn parked_response(
    service: &MailService,
    snapshot: &DraftSnapshot,
    parked: &ParkedSend,
    _record: &Json,
) -> MailResult<Json> {
    let approval_id = parked.approval.id.as_str();
    let draft = drafts::get(service, &snapshot.draft_id)?;
    let attachments = snapshot
        .attachments
        .iter()
        .map(|item| {
            Json::object(vec![
                ("name", Json::string(util::str_field(item, "name"))),
                (
                    "size_bytes",
                    item.get("size_bytes").cloned().unwrap_or(Json::from(0u64)),
                ),
                ("sha256", Json::string(util::str_field(item, "sha256"))),
            ])
        })
        .collect();
    Ok(Json::object(vec![
        ("draft", draft),
        ("approval_id", Json::string(approval_id)),
        ("approval", parked.approval.to_json()),
        ("state", Json::string("pending_approval")),
        (
            "review",
            Json::object(vec![
                ("summary", Json::string(&parked.summary)),
                ("summary_truncated", Json::from(parked.summary_truncated)),
                ("text", Json::string(&parked.review)),
                ("payload_sha256", Json::string(&snapshot.digest)),
                ("attachments", Json::Array(attachments)),
            ]),
        ),
    ]))
}

fn draft_id_of(snapshot: &DraftSnapshot) -> String {
    snapshot.draft_id.clone()
}

pub(crate) fn validate_send_account(
    service: &MailService,
    account: &Json,
    snapshot: &DraftSnapshot,
) -> MailResult<()> {
    let status = util::str_field(account, "status");
    if status == "disconnected" {
        return Err(MailError::conflict(
            "account_disconnected",
            "reconnect the sending account before sending",
        ));
    }
    if status == "expired" {
        return Err(MailError::conflict(
            "account_expired",
            "the sending account needs to reconnect before sending",
        ));
    }
    if !drafts::cap_enabled(account, "send") {
        return Err(MailError::conflict(
            "permission_denied",
            "the sending account does not have permission to send mail; reconnect with the required scope",
        ));
    }
    if snapshot.to.is_empty() && snapshot.cc.is_empty() && snapshot.bcc.is_empty() {
        return Err(MailError::new(
            400,
            "recipients_required",
            "add at least one recipient before requesting a send",
        ));
    }
    let from = util::normalize_email(&snapshot.from).map_err(|_| {
        MailError::conflict(
            "sender_invalid",
            "the sending account has no valid From address; reconnect the account",
        )
    })?;
    let allowed = allowed_send_as(service, account)?;
    if !allowed
        .iter()
        .any(|email| email.eq_ignore_ascii_case(&from))
    {
        return Err(MailError::conflict(
            "send_as_not_allowed",
            format!("{from} is not a verified send-as address for this account"),
        ));
    }
    Ok(())
}

fn allowed_send_as(service: &MailService, account: &Json) -> MailResult<Vec<String>> {
    let send_as = super::super::providers::send_as(service, account)?;
    Ok(send_as
        .get("send_as")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter(|item| {
            item.get("verified")
                .and_then(Json::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|item| util::opt_str(item, "email"))
        .collect())
}

fn start_run(
    service: &MailService,
    run_id: &str,
    snapshot: &DraftSnapshot,
    now: &str,
) -> MailResult<()> {
    let start = RunStart {
        run_id: run_id.to_string(),
        session_id: None,
        prompt: snapshot.intent.clone(),
        bot_id: "default".to_string(),
        backend: "mail".to_string(),
        provider: "hutch".to_string(),
        model: "mail".to_string(),
        routing_chain: Vec::new(),
        routing_index: 0,
        turn: 1,
        occurred_at: now.to_string(),
    };
    service
        .store
        .start_run_from(start, "mail")
        .map(|_| ())
        .map_err(|error| MailError::new(503, "store_unavailable", error.to_string()))
}

fn append_proposal(
    service: &MailService,
    run_id: &str,
    tool_call_id: &str,
    snapshot: &DraftSnapshot,
    now: &str,
) -> MailResult<()> {
    let mut arguments = drafts::view(&snapshot.to_json());
    drafts::validate_set(
        &mut arguments,
        "body",
        Json::string(format!(
            "[omitted from transcript; sha256 {}]",
            crate::sha256::sha256_hex(snapshot.body.as_bytes())
        )),
    );
    let raw_input = Json::object(vec![
        ("tool", Json::string("mail.send")),
        ("arguments", arguments),
    ]);
    let payload = payload::tool_proposed(&payload::ToolProposed {
        tool_call_id,
        tool_name: "mail.send",
        raw_input,
        status: "pending",
        approval_id: None,
        proposed_at: now,
    });
    service
        .store
        .append(RecordDraft::new(
            EventType::ToolProposed,
            run_id,
            now,
            Source::hutch("mail:send"),
            payload,
        ))
        .map(|_| ())
        .map_err(|error| MailError::new(503, "store_unavailable", error.to_string()))
}

pub(crate) fn send_action(snapshot: &DraftSnapshot, review: &str, provider_label: &str) -> Action {
    let recipients: Vec<String> = snapshot
        .to
        .iter()
        .chain(snapshot.cc.iter())
        .chain(snapshot.bcc.iter())
        .cloned()
        .collect();
    let attachments = snapshot
        .attachments
        .iter()
        .map(|item| Attachment {
            name: util::str_field(item, "name").to_string(),
            size_bytes: item.get("size_bytes").and_then(Json::as_u64).unwrap_or(0),
            content_type: Some(util::str_field(item, "content_type").to_string()),
        })
        .collect();
    Action {
        class: ActionClass::Send,
        tool: "mail.send".to_string(),
        target: Target {
            kind: TargetKind::Recipient,
            value: recipients.join(", "),
            display: Some(format!("Email via {provider_label}")),
        },
        intent: snapshot.intent.clone(),
        content_summary: Some(review.to_string()),
        recipients,
        attachments,
        amount: None,
        reversible: false,
    }
}
