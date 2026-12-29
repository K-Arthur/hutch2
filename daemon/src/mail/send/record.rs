//! Send ledger file access, receipt events and transcript helpers.

use crate::json::Json;
use crate::policy::Approval;
use crate::store::{EventType, RecordDraft, Source, TerminalRun, TerminalState, payload};

use super::super::accounts;
use super::super::drafts::{self, DraftSnapshot};
use super::super::profile;
use super::super::service::MailService;
use super::super::store as mail_store;
use super::super::types::{MailError, MailResult};
use super::super::util;

pub(crate) fn load_sends(service: &MailService) -> MailResult<Vec<Json>> {
    let (sends, _) = mail_store::load_list(&service.app_data, "sends.json")?;
    Ok(sends)
}

pub(crate) fn save_sends(service: &MailService, sends: &[Json]) -> MailResult<()> {
    mail_store::save_list(&service.app_data, "sends.json", "sends", sends, Vec::new())
}

pub(crate) fn find_send<'a>(sends: &'a [Json], approval_id: &str) -> Option<&'a Json> {
    sends
        .iter()
        .find(|item| util::str_field(item, "approval_id") == approval_id)
}

pub(crate) fn find_send_for_draft<'a>(sends: &'a [Json], draft_id: &str) -> Option<&'a Json> {
    sends
        .iter()
        .rev()
        .find(|item| util::str_field(item, "draft_id") == draft_id)
}

pub(crate) fn update_send<F>(
    service: &MailService,
    approval_id: &str,
    change: F,
) -> MailResult<Json>
where
    F: FnOnce(&mut Json),
{
    let _guard = service.lock_store();
    let mut sends = load_sends(service)?;
    let Some(slot) = sends
        .iter_mut()
        .find(|item| util::str_field(item, "approval_id") == approval_id)
    else {
        return Err(MailError::not_found(
            "send_not_found",
            format!("no mail send is bound to approval {approval_id}"),
        ));
    };
    change(slot);
    drafts::validate_set(slot, "updated_at", Json::string(crate::time::now_rfc3339()));
    let updated = slot.clone();
    save_sends(service, &sends)?;
    Ok(updated)
}

pub(crate) fn send_event(send: &Json) -> Json {
    Json::object(vec![
        ("send_id", Json::string(util::str_field(send, "send_id"))),
        ("draft_id", Json::string(util::str_field(send, "draft_id"))),
        (
            "approval_id",
            Json::string(util::str_field(send, "approval_id")),
        ),
        (
            "account_id",
            Json::string(util::str_field(send, "account_id")),
        ),
        ("state", Json::string(util::str_field(send, "state"))),
    ])
}

pub(crate) fn emit_send(service: &MailService, send: &Json) {
    service.emit("mail.send.state", send_event(send));
}

pub(super) fn end_run(
    service: &MailService,
    run_id: &str,
    state: TerminalState,
    detail: &str,
) -> MailResult<()> {
    let ended_at = crate::time::now_rfc3339();
    let terminal = TerminalRun {
        run_id: run_id.to_string(),
        state,
        detail: detail.to_string(),
        ended_at,
    };
    match service.store.end_run(&terminal) {
        Ok(_) => Ok(()),
        Err(crate::store::StoreError::UnknownRun(_)) => Ok(()),
        Err(error) => Err(MailError::new(503, "store_unavailable", error.to_string())),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_receipt(
    service: &MailService,
    run_id: &str,
    tool_call_id: &str,
    approval_id: &str,
    output: &str,
    outcome: &str,
    kind: &str,
    failed: bool,
    now: &str,
) -> MailResult<()> {
    let scrubbed = service.scrub_text(output);
    let receipt = payload::Receipt {
        receipt_id: format!("receipt-{tool_call_id}"),
        kind: kind.to_string(),
        tool_call_id: tool_call_id.to_string(),
        approval_id: Some(approval_id.to_string()),
        outcome: outcome.to_string(),
        command: None,
        target: Some("mail:draft".to_string()),
        output: Some(scrubbed.clone()),
        output_truncated: false,
        recorded_at: now.to_string(),
        source_form: "embedded".to_string(),
    };
    let (event, payload) = if failed {
        (
            EventType::ToolExecuted,
            payload::tool_executed(&payload::ToolExecuted {
                tool_call_id: tool_call_id.to_string(),
                tool_name: "mail.send".to_string(),
                status: "failed".to_string(),
                started_at: now.to_string(),
                ended_at: now.to_string(),
                output: Some(scrubbed),
                output_truncated: false,
                receipt,
            }),
        )
    } else {
        (EventType::ReceiptStored, payload::receipt_stored(&receipt))
    };
    service
        .store
        .append(RecordDraft::new(
            event,
            run_id,
            now,
            Source::hutch("mail:send"),
            payload,
        ))
        .map(|_| ())
        .map_err(|error| MailError::new(503, "store_unavailable", error.to_string()))
}

pub(crate) fn pending_response(service: &MailService, draft: &Json) -> MailResult<Json> {
    let sends = load_sends(service)?;
    let approval_ref = util::str_field(draft, "approval_id");
    let send = find_send(&sends, approval_ref)
        .or_else(|| find_send_for_draft(&sends, util::str_field(draft, "id")))
        .ok_or_else(|| MailError::new(500, "send_state_missing", "the draft has no send record"))?;
    let approval_id = util::str_field(send, "approval_id");
    let state = util::str_field(draft, "state");
    let mut fields = vec![
        ("draft", drafts::view(draft)),
        ("approval_id", Json::string(approval_id)),
        ("state", Json::string(state)),
    ];
    if let Some(approval) = service
        .gate
        .approval(approval_id)
        .map_err(|error| MailError::new(503, "policy_unavailable", error))?
    {
        fields.push(("approval", approval.to_json()));
    }
    if let Some(snapshot) = send.get("snapshot") {
        let snapshot = DraftSnapshot::from_json(snapshot);
        let account = accounts::find(service, &snapshot.account_id).ok();
        let provider = account.as_ref().and_then(profile::resolve_account_provider);
        let label = provider.map_or("email", |item| item.label());
        let review = drafts::review_text(&snapshot, label);
        let (summary, truncated) = drafts::review_summary(&snapshot);
        fields.push((
            "review",
            Json::object(vec![
                ("summary", Json::string(summary)),
                ("summary_truncated", Json::from(truncated)),
                ("text", Json::string(review)),
                ("payload_sha256", Json::string(&snapshot.digest)),
            ]),
        ));
    }
    Ok(Json::object(fields))
}

pub(crate) fn approval_of(service: &MailService, approval_id: &str) -> MailResult<Approval> {
    service
        .gate
        .approval(approval_id)
        .map_err(|error| MailError::new(503, "policy_unavailable", error))?
        .ok_or_else(|| {
            MailError::not_found(
                "approval_not_found",
                format!("approval {approval_id} is missing"),
            )
        })
}
