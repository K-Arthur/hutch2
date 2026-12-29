//! Gmail REST API provider: search/read, labels/folders, send and reversible
//! label operations. Uses the account's OAuth token and the shared transport.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::accounts;
use super::super::oauth;
use super::super::profile;
use super::super::service::MailService;
use super::super::types::{
    MailError, MailResult, OutgoingMessage, SearchPage, SendReceipt, ThreadSummary, ThreadView,
};
use super::super::util;
use super::http::{self, Reply};
use parse::{
    message_view, parse_labels, parse_profile_email, parse_send_as, thread_summary, thread_view,
};

mod actions;
mod parse;

pub use actions::{apply_action, revoke, undo_action};

const BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const METADATA_HEADERS: &[&str] = &[
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
];

struct Gmail<'a> {
    transport: &'a dyn HttpTransport,
    token: String,
}

impl<'a> Gmail<'a> {
    fn client(service: &'a MailService, account: &Json) -> MailResult<Self> {
        let tokens = oauth::ensure_tokens(service, account)?;
        Ok(Self {
            transport: &*service.transport,
            token: tokens.access_token,
        })
    }

    fn get(&self, path: &str) -> MailResult<Reply> {
        let url = format!("{BASE}{path}");
        http::send(
            self.transport,
            "GET",
            &url,
            Some(&self.token),
            Vec::new(),
            None,
            "Gmail",
        )
    }

    fn post(&self, path: &str, body: &Json) -> MailResult<Reply> {
        let url = format!("{BASE}{path}");
        http::send(
            self.transport,
            "POST",
            &url,
            Some(&self.token),
            vec![("Content-Type".to_string(), "application/json".to_string())],
            http::json_body(Some(body)),
            "Gmail",
        )
    }

    fn labels(
        &self,
    ) -> MailResult<(
        Vec<super::super::types::Folder>,
        Vec<super::super::types::Folder>,
    )> {
        let reply = http::ensure_ok(self.get("/labels?maxResults=250")?, "Gmail")?;
        Ok(parse_labels(&reply.json()?))
    }

    fn resolve_label(&self, wanted: &str) -> MailResult<String> {
        let (folders, labels) = self.labels()?;
        for item in folders.iter().chain(labels.iter()) {
            if item.id == wanted || item.name.eq_ignore_ascii_case(wanted) {
                return Ok(item.id.clone());
            }
        }
        Err(MailError::not_found(
            "label_not_found",
            format!("Gmail has no label or folder named {wanted}"),
        ))
    }
}

pub fn test(service: &MailService, account: &Json) -> MailResult<Json> {
    let client = Gmail::client(service, account)?;
    let profile_reply = http::ensure_ok(client.get("/profile")?, "Gmail")?;
    let email = parse_profile_email(&profile_reply.json()?).or_else(|| {
        account
            .get("email")
            .and_then(Json::as_str)
            .map(str::to_string)
    });
    let (folders, labels) = client.labels()?;
    let tokens = oauth::ensure_tokens(service, account)?;
    let missing =
        accounts::missing_core_scopes(super::super::types::ProviderKind::Gmail, &tokens.scopes);
    let status = if missing.is_empty() {
        "connected"
    } else {
        "permission_denied"
    };
    Ok(Json::object(vec![
        ("email", Json::from(email)),
        ("status", Json::string(status)),
        ("last_error", Json::Null),
        ("scopes_granted", util::str_array(&tokens.scopes)),
        (
            "capabilities",
            profile::capabilities_for(super::super::types::ProviderKind::Gmail, &tokens.scopes)
                .to_json(),
        ),
        (
            "folders",
            Json::Array(folders.iter().map(|item| item.to_json()).collect()),
        ),
        (
            "labels",
            Json::Array(labels.iter().map(|item| item.to_json()).collect()),
        ),
    ]))
}

pub fn folders(service: &MailService, account: &Json) -> MailResult<Json> {
    let client = Gmail::client(service, account)?;
    let (folders, labels) = client.labels()?;
    Ok(folders_labels_json(account, &folders, &labels))
}

fn folders_labels_json(
    account: &Json,
    folders: &[super::super::types::Folder],
    labels: &[super::super::types::Folder],
) -> Json {
    Json::object(vec![
        (
            "account_id",
            Json::string(account.get("id").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "folders",
            Json::Array(folders.iter().map(|item| item.to_json()).collect()),
        ),
        (
            "labels",
            Json::Array(labels.iter().map(|item| item.to_json()).collect()),
        ),
    ])
}

pub fn send_as(service: &MailService, account: &Json) -> MailResult<Json> {
    let client = Gmail::client(service, account)?;
    let primary = account
        .get("email")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let reply = client.get("/settings/sendAs")?;
    if (200..300).contains(&reply.status) {
        let list = parse_send_as(&reply.json()?, &primary);
        return Ok(Json::object(vec![
            (
                "send_as",
                Json::Array(list.iter().map(|item| item.to_json()).collect()),
            ),
            ("aliases_unavailable", Json::Null),
        ]));
    }
    if matches!(reply.status, 401 | 403 | 404) {
        return Ok(Json::object(vec![
            (
                "send_as",
                Json::Array(vec![Json::object(vec![
                    ("email", Json::string(&primary)),
                    ("name", Json::Null),
                    ("default", Json::from(true)),
                    ("verified", Json::from(true)),
                ])]),
            ),
            (
                "aliases_unavailable",
                Json::string(
                    "Gmail aliases need the gmail.settings.basic scope; only the primary address is available",
                ),
            ),
        ]));
    }
    Err(http::error_from_reply(&reply, "Gmail"))
}

pub fn search(
    service: &MailService,
    account: &Json,
    query: &super::super::types::SearchQuery,
) -> MailResult<SearchPage> {
    let client = Gmail::client(service, account)?;
    let limit = query.limit.clamp(1, 25);
    let mut params: Vec<String> = vec![format!("maxResults={limit}")];
    if let Some(token) = &query.page_token
        && !token.is_empty()
    {
        params.push(format!("pageToken={}", util::url_encode(token)));
    }
    if let Some(folder) = &query.folder
        && !folder.is_empty()
    {
        params.push(format!("labelIds={}", util::url_encode(folder)));
    }
    let criteria = search_query_text(query)?;
    if !criteria.is_empty() {
        params.push(format!("q={}", util::url_encode(&criteria)));
    }
    let path = format!("/threads?{}", params.join("&"));
    let reply = http::ensure_ok(client.get(&path)?, "Gmail")?;
    let doc = reply.json()?;
    let mut threads = Vec::new();
    for item in doc.get("threads").and_then(Json::as_array).unwrap_or(&[]) {
        let id = util::str_field(item, "id");
        if id.is_empty() {
            continue;
        }
        threads.push(fetch_summary(&client, id)?);
    }
    Ok(SearchPage {
        threads,
        next_page_token: util::opt_str(&doc, "nextPageToken"),
    })
}

fn search_query_text(query: &super::super::types::SearchQuery) -> MailResult<String> {
    let mut parts: Vec<String> = Vec::new();
    let base = query.query.trim();
    if !base.is_empty() {
        parts.push(base.to_string());
    }
    if query.unread {
        parts.push("is:unread".to_string());
    }
    if query.important {
        parts.push("is:important".to_string());
    }
    if let Some(label) = &query.label
        && !label.is_empty()
    {
        if label.contains('"') {
            return Err(MailError::bad_request("label name contains a quote"));
        }
        parts.push(format!("label:\"{label}\""));
    }
    Ok(parts.join(" "))
}

fn fetch_summary(client: &Gmail, thread_id: &str) -> MailResult<ThreadSummary> {
    let mut headers = String::new();
    for name in METADATA_HEADERS {
        headers.push_str(&format!("&metadataHeaders={}", util::url_encode(name)));
    }
    let path = format!(
        "/threads/{}?format=metadata{headers}",
        util::url_encode(thread_id)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Gmail")?;
    Ok(thread_summary(&reply.json()?))
}

pub fn thread(service: &MailService, account: &Json, thread_id: &str) -> MailResult<ThreadView> {
    let client = Gmail::client(service, account)?;
    let path = format!("/threads/{}?format=full", util::url_encode(thread_id));
    let reply = match client.get(&path)? {
        reply if (200..300).contains(&reply.status) => reply,
        reply if reply.status == 404 => {
            return Err(MailError::not_found(
                "thread_not_found",
                format!("Gmail thread {thread_id} was not found"),
            ));
        }
        reply => return Err(http::error_from_reply(&reply, "Gmail")),
    };
    Ok(thread_view(&reply.json()?, thread_id))
}

pub fn send(
    service: &MailService,
    account: &Json,
    outgoing: &OutgoingMessage,
) -> MailResult<SendReceipt> {
    let client = Gmail::client(service, account)?;
    let raw = super::super::mime::build_outgoing(outgoing, true);
    let encoded = crate::subscription::encoding::base64url(&raw);
    let reply = http::ensure_ok(
        client.post(
            "/messages/send",
            &Json::object(vec![("raw", Json::string(encoded))]),
        )?,
        "Gmail",
    )?;
    let doc = reply.json()?;
    let id = util::opt_str(&doc, "id")
        .ok_or_else(|| MailError::new(502, "provider_bad_response", "Gmail sent no message id"))?;
    Ok(SendReceipt {
        provider_message_id: id,
        provider_thread_id: util::opt_str(&doc, "threadId"),
    })
}

pub fn reconcile_sent(
    service: &MailService,
    account: &Json,
    message_id: &str,
) -> MailResult<Option<SendReceipt>> {
    let client = Gmail::client(service, account)?;
    let bare = message_id.trim_matches(['<', '>']);
    let query = format!("rfc822msgid:{bare}");
    let path = format!("/messages?maxResults=5&q={}", util::url_encode(&query));
    let reply = http::ensure_ok(client.get(&path)?, "Gmail")?;
    let doc = reply.json()?;
    for item in doc.get("messages").and_then(Json::as_array).unwrap_or(&[]) {
        let id = util::str_field(item, "id");
        if id.is_empty() {
            continue;
        }
        let metadata_path = format!(
            "/messages/{}?format=metadata&metadataHeaders=Message-ID&metadataHeaders=In-Reply-To",
            util::url_encode(id)
        );
        let detail = http::ensure_ok(client.get(&metadata_path)?, "Gmail")?;
        let detail = detail.json()?;
        let view = message_view(&detail, "");
        let sent = view.labels.iter().any(|label| label == "SENT");
        let same_id = view
            .message_id
            .as_deref()
            .map(|value| value.trim_matches(['<', '>']) == bare)
            .unwrap_or(false);
        if sent && same_id {
            return Ok(Some(SendReceipt {
                provider_message_id: id.to_string(),
                provider_thread_id: util::opt_str(&detail, "threadId"),
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
