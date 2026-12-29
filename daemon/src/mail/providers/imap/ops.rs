//! IMAP/SMTP account operations routed through the provider dispatcher:
//! validation, folders, send-as, draftless send and Sent-folder reconciliation.

use crate::json::Json;

use super::super::super::service::MailService;
use super::super::super::types::{MailError, MailResult, OutgoingMessage, SendReceipt};
use super::super::super::util;
use super::super::smtp;
use super::read::search_command;
use super::{config_from_account, config_from_payload, listed_folders};

pub(super) fn map_imap_error(error: MailError, _label: &str) -> MailError {
    if error.code == "auth_failed" {
        MailError::new(409, "imap_auth_failed", error.message)
    } else if error.code == "mail_unreachable" {
        MailError::new(502, "imap_unreachable", error.message).retryable(true)
    } else {
        error
    }
}

pub(super) fn map_smtp_error(error: MailError) -> MailError {
    if error.code == "smtp_auth_failed" || error.code == "auth_failed" {
        MailError::new(409, "smtp_auth_failed", error.message)
    } else if error.code == "mail_unreachable" || error.code == "smtp_unreachable" {
        MailError::new(502, "smtp_unreachable", error.message).retryable(true)
    } else {
        error
    }
}

pub fn validate(_service: &MailService, body: &Json) -> MailResult<Json> {
    let config = config_from_payload(body)?;
    let folders = listed_folders(&config).map_err(|error| map_imap_error(error, "IMAP"))?;
    smtp::validate(
        &config.smtp_host,
        config.smtp_port,
        config.smtp_tls,
        &config.smtp_username,
        &config.smtp_password,
    )
    .map_err(map_smtp_error)?;
    let capabilities = super::super::super::profile::imap_capabilities(&folders, true);
    Ok(Json::object(vec![
        ("ok", Json::from(true)),
        ("email", Json::string(&config.email)),
        (
            "folders",
            Json::Array(folders.iter().map(|item| item.to_json()).collect()),
        ),
        ("labels", Json::Array(Vec::new())),
        ("capabilities", capabilities.to_json()),
        ("warnings", util::str_array(&config.warnings)),
    ]))
}

pub fn test(service: &MailService, account: &Json) -> MailResult<Json> {
    let config = config_from_account(service, account)?;
    let folders = listed_folders(&config).map_err(|error| map_imap_error(error, "IMAP"))?;
    smtp::validate(
        &config.smtp_host,
        config.smtp_port,
        config.smtp_tls,
        &config.smtp_username,
        &config.smtp_password,
    )
    .map_err(map_smtp_error)?;
    let capabilities = super::super::super::profile::imap_capabilities(&folders, true);
    Ok(Json::object(vec![
        ("email", Json::string(&config.email)),
        ("status", Json::string("connected")),
        ("last_error", Json::Null),
        ("scopes_granted", Json::Array(Vec::new())),
        ("capabilities", capabilities.to_json()),
        (
            "folders",
            Json::Array(folders.iter().map(|item| item.to_json()).collect()),
        ),
        ("labels", Json::Array(Vec::new())),
    ]))
}

pub fn folders(service: &MailService, account: &Json) -> MailResult<Json> {
    let config = config_from_account(service, account)?;
    let folders = listed_folders(&config).map_err(|error| map_imap_error(error, "IMAP"))?;
    Ok(Json::object(vec![
        (
            "account_id",
            Json::string(account.get("id").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "folders",
            Json::Array(folders.iter().map(|item| item.to_json()).collect()),
        ),
        ("labels", Json::Array(Vec::new())),
        (
            "labels_unavailable",
            Json::string("IMAP has folders, not labels; use move with a folder"),
        ),
        (
            "capabilities",
            super::super::super::profile::imap_capabilities(&folders, true).to_json(),
        ),
    ]))
}

pub fn send_as(service: &MailService, account: &Json) -> MailResult<Json> {
    let config = config_from_account(service, account)?;
    Ok(Json::object(vec![
        (
            "send_as",
            Json::Array(vec![Json::object(vec![
                ("email", Json::string(&config.from_address)),
                ("name", Json::from(config.display_name.clone())),
                ("default", Json::from(true)),
                ("verified", Json::from(true)),
            ])]),
        ),
        ("aliases_unavailable", Json::Null),
    ]))
}

pub fn prepare(
    _service: &MailService,
    _account: &Json,
    outgoing: &OutgoingMessage,
) -> MailResult<super::super::PreparedSend> {
    Ok(super::super::PreparedSend {
        provider_draft_id: None,
        provider_thread_id: None,
        provider_message_id: None,
        internet_message_id: Some(outgoing.message_id.trim_matches(['<', '>']).to_string()),
    })
}

pub fn send_prepared(
    service: &MailService,
    account: &Json,
    outgoing: &OutgoingMessage,
    _prepared: &super::super::PreparedSend,
) -> MailResult<SendReceipt> {
    let config = config_from_account(service, account)?;
    let raw = super::super::super::mime::build_outgoing(outgoing, false);
    let recipients: Vec<String> = outgoing
        .to
        .iter()
        .chain(outgoing.cc.iter())
        .chain(outgoing.bcc.iter())
        .cloned()
        .collect();
    smtp::send(
        service,
        &config.smtp_host,
        config.smtp_port,
        config.smtp_tls,
        &config.smtp_username,
        &config.smtp_password,
        &outgoing.from,
        &recipients,
        &raw,
    )
    .map_err(map_smtp_error)?;
    Ok(SendReceipt {
        provider_message_id: outgoing.message_id.trim_matches(['<', '>']).to_string(),
        provider_thread_id: None,
    })
}

pub fn reconcile_sent(
    service: &MailService,
    account: &Json,
    local_message_id: &str,
    _prepared: &super::super::PreparedSend,
) -> MailResult<Option<SendReceipt>> {
    let config = config_from_account(service, account)?;
    let folders = listed_folders(&config).map_err(|error| map_imap_error(error, "IMAP"))?;
    let Some(sent) = folders.iter().find(|folder| {
        folder.role.as_deref() == Some("sent")
            || folder.name.eq_ignore_ascii_case("sent")
            || folder.name.eq_ignore_ascii_case("sent items")
            || folder.name.eq_ignore_ascii_case("[gmail]/sent mail")
    }) else {
        return Ok(None);
    };
    let bare = local_message_id.trim_matches(['<', '>']);
    let id = format!("<{}>", super::escape_quoted(bare));
    let command = format!("UID SEARCH HEADER \"Message-ID\" \"{id}\"");
    let output = search_command(&config, &sent.name, &command)?;
    let uids = super::read::parse_search_uids(&output);
    if uids.is_empty() {
        return Ok(None);
    }
    Ok(Some(SendReceipt {
        provider_message_id: bare.to_string(),
        provider_thread_id: None,
    }))
}

pub fn revoke(_account: &Json) -> Json {
    super::revoke_account(_account)
}
