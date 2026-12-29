//! Draft-backed Microsoft Graph send: create a draft (reply keeps the thread),
//! persist its id, then send that same draft so a retry cannot duplicate mail.

use crate::json::Json;

use super::super::super::encoding::base64_encode;
use super::super::super::service::MailService;
use super::super::super::types::{MailError, MailResult, OutgoingMessage, SendReceipt};
use super::super::super::util;
use super::super::PreparedSend;
use super::super::http::{self, Reply};
use super::Graph;

pub fn prepare(
    service: &MailService,
    account: &Json,
    outgoing: &OutgoingMessage,
) -> MailResult<PreparedSend> {
    let client = Graph::client(service, account)?;
    let parent = reply_parent(&client, outgoing)?;
    let draft_id = match parent {
        Some(parent_id) => create_reply_draft(&client, &parent_id, outgoing)?,
        None => create_new_draft(&client, outgoing)?,
    };
    identity(&client, &draft_id)
}

fn reply_parent(client: &Graph, outgoing: &OutgoingMessage) -> MailResult<Option<String>> {
    if let Some(parent) = &outgoing.reply_to_provider_id {
        if parent.trim().is_empty() {
            return Err(MailError::bad_request(
                "reply_to_provider_id must not be empty",
            ));
        }
        return Ok(Some(parent.clone()));
    }
    let Some(in_reply_to) = &outgoing.in_reply_to else {
        return Ok(None);
    };
    let escaped = in_reply_to.replace('\'', "''");
    let id = if escaped.starts_with('<') && escaped.ends_with('>') {
        escaped.clone()
    } else {
        format!("<{escaped}>")
    };
    let filter = format!("internetMessageId eq '{id}'");
    let path = format!(
        "/me/messages?$filter={}&$select=id&$top=1",
        util::url_encode(&filter)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    let found = doc
        .get("value")
        .and_then(Json::as_array)
        .and_then(<[Json]>::first)
        .and_then(|item| util::opt_str(item, "id"));
    found.map(Some).ok_or_else(|| {
        MailError::not_found(
            "thread_parent_not_found",
            "the message being replied to was not found in this Microsoft 365 mailbox",
        )
    })
}

fn create_reply_draft(
    client: &Graph,
    parent_id: &str,
    outgoing: &OutgoingMessage,
) -> MailResult<String> {
    let path = format!("/me/messages/{}/createReply", util::url_encode(parent_id));
    let empty = Json::object(vec![]);
    let reply = http::ensure_ok(
        client.request("POST", &path, Some(&empty))?,
        "Microsoft 365",
    )?;
    let draft = reply.json()?;
    let draft_id = util::opt_str(&draft, "id").ok_or_else(|| {
        MailError::new(
            502,
            "provider_bad_response",
            "createReply returned no draft id",
        )
    })?;
    update_draft(client, &draft_id, outgoing)?;
    add_attachments(client, &draft_id, &outgoing.attachments)?;
    Ok(draft_id)
}

fn create_new_draft(client: &Graph, outgoing: &OutgoingMessage) -> MailResult<String> {
    let body = message_json(outgoing, true);
    let reply = http::ensure_ok(
        client.send_json("POST", "/me/messages", &body)?,
        "Microsoft 365",
    )?;
    let draft = reply.json()?;
    util::opt_str(&draft, "id").ok_or_else(|| {
        MailError::new(
            502,
            "provider_bad_response",
            "Microsoft 365 returned no draft id",
        )
    })
}

fn update_draft(client: &Graph, draft_id: &str, outgoing: &OutgoingMessage) -> MailResult<()> {
    let body = message_json(outgoing, false);
    let path = format!("/me/messages/{}", util::url_encode(draft_id));
    http::ensure_ok(client.send_json("PATCH", &path, &body)?, "Microsoft 365")?;
    Ok(())
}

fn add_attachments(
    client: &Graph,
    draft_id: &str,
    attachments: &[super::super::super::types::OutgoingAttachment],
) -> MailResult<()> {
    for attachment in attachments {
        let body = Json::object(vec![
            (
                "@odata.type",
                Json::string("#microsoft.graph.fileAttachment"),
            ),
            (
                "name",
                Json::string(util::sanitize_token(&attachment.name, "attachment")),
            ),
            ("contentType", Json::string(&attachment.content_type)),
            (
                "contentBytes",
                Json::string(base64_encode(&attachment.data, false)),
            ),
        ]);
        let path = format!("/me/messages/{}/attachments", util::url_encode(draft_id));
        http::ensure_ok(client.send_json("POST", &path, &body)?, "Microsoft 365")?;
    }
    Ok(())
}

fn recipients(addresses: &[String]) -> Json {
    Json::Array(
        addresses
            .iter()
            .map(|address| {
                Json::object(vec![(
                    "emailAddress",
                    Json::object(vec![("address", Json::string(address))]),
                )])
            })
            .collect(),
    )
}

fn message_json(outgoing: &OutgoingMessage, with_attachments: bool) -> Json {
    let mut fields = vec![
        ("subject", Json::string(&outgoing.subject)),
        (
            "body",
            Json::object(vec![
                ("contentType", Json::string("Text")),
                ("content", Json::string(&outgoing.body)),
            ]),
        ),
        ("toRecipients", recipients(&outgoing.to)),
        ("ccRecipients", recipients(&outgoing.cc)),
        ("bccRecipients", recipients(&outgoing.bcc)),
    ];
    if with_attachments && !outgoing.attachments.is_empty() {
        let attachments = outgoing
            .attachments
            .iter()
            .map(|attachment| {
                Json::object(vec![
                    (
                        "@odata.type",
                        Json::string("#microsoft.graph.fileAttachment"),
                    ),
                    (
                        "name",
                        Json::string(util::sanitize_token(&attachment.name, "attachment")),
                    ),
                    ("contentType", Json::string(&attachment.content_type)),
                    (
                        "contentBytes",
                        Json::string(base64_encode(&attachment.data, false)),
                    ),
                ])
            })
            .collect();
        fields.push(("attachments", Json::Array(attachments)));
    }
    Json::object(fields)
}

fn identity(client: &Graph, draft_id: &str) -> MailResult<PreparedSend> {
    let path = format!(
        "/me/messages/{}?$select=id,conversationId,internetMessageId",
        util::url_encode(draft_id)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    Ok(PreparedSend {
        provider_draft_id: Some(draft_id.to_string()),
        provider_thread_id: util::opt_str(&doc, "conversationId"),
        provider_message_id: None,
        internet_message_id: util::opt_str(&doc, "internetMessageId"),
    })
}

pub fn send_prepared(
    service: &MailService,
    account: &Json,
    _outgoing: &OutgoingMessage,
    prepared: &PreparedSend,
) -> MailResult<SendReceipt> {
    let client = Graph::client(service, account)?;
    let draft_id = prepared.provider_draft_id.as_deref().ok_or_else(|| {
        MailError::new(
            500,
            "send_state_corrupt",
            "the Microsoft send has no draft id",
        )
    })?;
    let path = format!("/me/messages/{}/send", util::url_encode(draft_id));
    match client.request("POST", &path, None) {
        Ok(reply) if (200..300).contains(&reply.status) => Ok(receipt(prepared, draft_id)),
        Ok(reply) => failed_send_reply(&client, prepared, &reply),
        Err(error) if error.retryable => retry_after_transport(&client, prepared, draft_id),
        Err(error) => Err(error),
    }
}

fn receipt(prepared: &PreparedSend, draft_id: &str) -> SendReceipt {
    SendReceipt {
        provider_message_id: draft_id.to_string(),
        provider_thread_id: prepared.provider_thread_id.clone(),
    }
}

fn retry_after_transport(
    client: &Graph,
    prepared: &PreparedSend,
    draft_id: &str,
) -> MailResult<SendReceipt> {
    match draft_status(client, draft_id) {
        Some(true) => {
            let retry = draft_send(client, draft_id);
            if let Ok(reply) = retry
                && (200..300).contains(&reply.status)
            {
                return Ok(receipt(prepared, draft_id));
            }
            reconcile_or_uncertain(client, prepared)
        }
        Some(false) | None => reconcile_or_uncertain(client, prepared),
    }
}

fn draft_send(client: &Graph, draft_id: &str) -> MailResult<Reply> {
    let path = format!("/me/messages/{}/send", util::url_encode(draft_id));
    client.request("POST", &path, None)
}

/// True when the draft still exists as a draft, false when it is gone, None
/// when the state could not be confirmed.
fn draft_status(client: &Graph, draft_id: &str) -> Option<bool> {
    let path = format!(
        "/me/messages/{}?$select=id,isDraft",
        util::url_encode(draft_id)
    );
    match client.get(&path) {
        Ok(reply) if (200..300).contains(&reply.status) => {
            let doc = reply.json().ok()?;
            Some(doc.get("isDraft").and_then(Json::as_bool).unwrap_or(true))
        }
        Ok(reply) if reply.status == 404 => Some(false),
        _ => None,
    }
}

fn failed_send_reply(
    client: &Graph,
    prepared: &PreparedSend,
    reply: &Reply,
) -> MailResult<SendReceipt> {
    if matches!(reply.status, 400 | 404)
        && let Ok(Some(receipt)) = reconcile_here(client, prepared)
    {
        return Ok(receipt);
    }
    Err(http::error_from_reply(reply, "Microsoft 365"))
}

fn reconcile_or_uncertain(client: &Graph, prepared: &PreparedSend) -> MailResult<SendReceipt> {
    match reconcile_here(client, prepared) {
        Ok(Some(receipt)) => Ok(receipt),
        Ok(None) => Err(MailError::new(
            409,
            "send_uncertain",
            "the send outcome could not be confirmed; Hutch will not resend it automatically",
        )),
        Err(error) => Err(MailError::new(
            409,
            "send_uncertain",
            format!(
                "the send outcome could not be confirmed ({})",
                error.message
            ),
        )),
    }
}

fn reconcile_here(client: &Graph, prepared: &PreparedSend) -> MailResult<Option<SendReceipt>> {
    let Some(internet_id) = prepared.internet_message_id.as_deref() else {
        return Ok(None);
    };
    let escaped = internet_id.replace('\'', "''");
    let filter = format!("internetMessageId eq '{escaped}'");
    let path = format!(
        "/me/mailFolders/sentitems/messages?$filter={}&$select=id,conversationId&$top=1",
        util::url_encode(&filter)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    let Some(item) = doc
        .get("value")
        .and_then(Json::as_array)
        .and_then(<[Json]>::first)
    else {
        return Ok(None);
    };
    let Some(id) = util::opt_str(item, "id") else {
        return Ok(None);
    };
    Ok(Some(SendReceipt {
        provider_message_id: id,
        provider_thread_id: util::opt_str(item, "conversationId")
            .or_else(|| prepared.provider_thread_id.clone()),
    }))
}

pub fn reconcile_sent(
    service: &MailService,
    account: &Json,
    prepared: &PreparedSend,
) -> MailResult<Option<SendReceipt>> {
    let client = Graph::client(service, account)?;
    reconcile_here(&client, prepared)
}
