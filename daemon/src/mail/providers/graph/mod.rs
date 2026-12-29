//! Microsoft Graph provider: mail read/search, folders, categories, actions
//! and draft-backed send. Tokens come from the account's keychain bundle.

use crate::json::Json;
use crate::provider::HttpTransport;

use super::super::accounts;
use super::super::oauth;
use super::super::profile;
use super::super::service::MailService;
use super::super::types::{
    MailError, MailResult, ProviderKind, SearchPage, SearchQuery, ThreadSummary, ThreadView,
};
use super::super::util;
use super::http::{self, Reply};

mod actions;
mod parse;
mod send;

pub use actions::{apply_action, undo_action};
pub use send::{prepare, reconcile_sent, send_prepared};

const BASE: &str = "https://graph.microsoft.com/v1.0";
const LIST_SELECT: &str = "id,conversationId,subject,from,toRecipients,ccRecipients,receivedDateTime,isRead,importance,categories,bodyPreview,internetMessageId,parentFolderId,hasAttachments";

pub(super) struct Graph<'a> {
    pub(super) transport: &'a dyn HttpTransport,
    pub(super) token: String,
}

impl<'a> Graph<'a> {
    pub(super) fn client(service: &'a MailService, account: &Json) -> MailResult<Self> {
        let tokens = oauth::ensure_tokens(service, account)?;
        Ok(Self {
            transport: &*service.transport,
            token: tokens.access_token,
        })
    }

    pub(super) fn request(
        &self,
        method: &str,
        path_or_url: &str,
        body: Option<&Json>,
    ) -> MailResult<Reply> {
        let url = if path_or_url.starts_with("https://") {
            if !path_or_url.starts_with("https://graph.microsoft.com/") {
                return Err(MailError::new(
                    400,
                    "invalid_page_token",
                    "the page token does not point at Microsoft Graph",
                ));
            }
            path_or_url.to_string()
        } else {
            format!("{BASE}{path_or_url}")
        };
        let mut headers = Vec::new();
        if body.is_some() {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }
        http::send(
            self.transport,
            method,
            &url,
            Some(&self.token),
            headers,
            http::json_body(body),
            "Microsoft 365",
        )
    }

    pub(super) fn get(&self, path_or_url: &str) -> MailResult<Reply> {
        self.request("GET", path_or_url, None)
    }

    pub(super) fn send_json(&self, method: &str, path: &str, body: &Json) -> MailResult<Reply> {
        self.request(method, path, Some(body))
    }

    pub(super) fn folders_raw(&self) -> MailResult<Vec<super::super::types::Folder>> {
        let reply = http::ensure_ok(self.get("/me/mailFolders?$top=100")?, "Microsoft 365")?;
        Ok(parse::parse_folders(&reply.json()?))
    }

    pub(super) fn categories_raw(
        &self,
    ) -> MailResult<(Vec<super::super::types::Folder>, Option<String>)> {
        let reply = self.get("/me/outlook/masterCategories")?;
        if (200..300).contains(&reply.status) {
            return Ok((parse::parse_categories(&reply.json()?), None));
        }
        if matches!(reply.status, 401 | 403 | 404) {
            return Ok((
                Vec::new(),
                Some(
                    "Microsoft 365 categories need the MailboxSettings.Read permission to list; you can still apply a category name".to_string(),
                ),
            ));
        }
        Err(http::error_from_reply(&reply, "Microsoft 365"))
    }
}

pub fn test(service: &MailService, account: &Json) -> MailResult<Json> {
    let client = Graph::client(service, account)?;
    let profile_reply = http::ensure_ok(
        client.get("/me?$select=mail,userPrincipalName,displayName")?,
        "Microsoft 365",
    )?;
    let profile = profile_reply.json()?;
    let email = profile
        .get("mail")
        .and_then(Json::as_str)
        .or_else(|| profile.get("userPrincipalName").and_then(Json::as_str))
        .map(str::to_ascii_lowercase)
        .or_else(|| {
            account
                .get("email")
                .and_then(Json::as_str)
                .map(str::to_string)
        });
    let folders = client.folders_raw()?;
    let (labels, _note) = client.categories_raw()?;
    let tokens = oauth::ensure_tokens(service, account)?;
    let missing = accounts::missing_core_scopes(ProviderKind::Microsoft365, &tokens.scopes);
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
            profile::capabilities_for(ProviderKind::Microsoft365, &tokens.scopes).to_json(),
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
    let client = Graph::client(service, account)?;
    let folders = client.folders_raw()?;
    let (labels, note) = client.categories_raw()?;
    Ok(Json::object(vec![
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
        ("labels_unavailable", Json::from(note)),
    ]))
}

pub fn send_as(service: &MailService, account: &Json) -> MailResult<Json> {
    let client = Graph::client(service, account)?;
    let profile_reply = http::ensure_ok(
        client.get("/me?$select=mail,userPrincipalName")?,
        "Microsoft 365",
    )?;
    let doc = profile_reply.json()?;
    let email = doc
        .get("mail")
        .and_then(Json::as_str)
        .or_else(|| doc.get("userPrincipalName").and_then(Json::as_str))
        .or_else(|| account.get("email").and_then(Json::as_str))
        .unwrap_or("")
        .to_ascii_lowercase();
    Ok(Json::object(vec![
        (
            "send_as",
            Json::Array(vec![Json::object(vec![
                ("email", Json::string(&email)),
                ("name", Json::Null),
                ("default", Json::from(true)),
                ("verified", Json::from(true)),
            ])]),
        ),
        (
            "aliases_unavailable",
            Json::string(
                "Microsoft 365 send-as aliases are not exposed by this integration; only the signed-in mailbox is used",
            ),
        ),
    ]))
}

pub fn search(
    service: &MailService,
    account: &Json,
    query: &SearchQuery,
) -> MailResult<SearchPage> {
    let client = Graph::client(service, account)?;
    let limit = query.limit.clamp(1, 25);
    let reply = if let Some(token) = query
        .page_token
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        client.get(token)?
    } else {
        client.get(&search_path(query, limit)?)?
    };
    let reply = http::ensure_ok(reply, "Microsoft 365")?;
    let doc = reply.json()?;
    let filtered = filter_search_messages(&doc, query);
    let page = build_search_page(&filtered, &doc);
    Ok(page)
}

fn search_path(query: &SearchQuery, limit: u32) -> MailResult<String> {
    let base = match &query.folder {
        Some(folder) if !folder.is_empty() => {
            format!("/me/mailFolders/{}/messages", util::url_encode(folder))
        }
        _ => "/me/messages".to_string(),
    };
    let mut params: Vec<String> = vec![
        format!("$top={limit}"),
        format!("$select={}", util::url_encode(LIST_SELECT)),
    ];
    let text = query.query.trim();
    if !text.is_empty() {
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
        params.push(format!(
            "$search={}",
            util::url_encode(&format!("\"{escaped}\""))
        ));
    } else {
        let filter = filter_expression(query);
        if let Some(filter) = filter {
            params.push(format!("$filter={}", util::url_encode(&filter)));
        }
        params.push(format!(
            "$orderby={}",
            util::url_encode("receivedDateTime desc")
        ));
    }
    Ok(format!("{base}?{}", params.join("&")))
}

fn filter_expression(query: &SearchQuery) -> Option<String> {
    let mut parts = Vec::new();
    if query.unread {
        parts.push("isRead eq false".to_string());
    }
    if query.important {
        parts.push("importance eq 'high'".to_string());
    }
    if let Some(label) = &query.label
        && !label.is_empty()
    {
        let escaped = label.replace('\'', "''");
        parts.push(format!("categories/any(c:c eq '{escaped}')"));
    }
    (!parts.is_empty()).then(|| parts.join(" and "))
}

fn filter_search_messages<'a>(doc: &'a Json, query: &SearchQuery) -> Vec<&'a Json> {
    let items = doc.get("value").and_then(Json::as_array).unwrap_or(&[]);
    if query.query.trim().is_empty() {
        return items.iter().collect();
    }
    items
        .iter()
        .filter(|msg| {
            let unread_ok =
                !query.unread || !msg.get("isRead").and_then(Json::as_bool).unwrap_or(true);
            let important_ok =
                !query.important || msg.get("importance").and_then(Json::as_str) == Some("high");
            let label_ok = match &query.label {
                Some(label) if !label.is_empty() => util::arr_strings(msg, "categories")
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(label)),
                _ => true,
            };
            unread_ok && important_ok && label_ok
        })
        .collect()
}

fn build_search_page(messages: &[&Json], doc: &Json) -> SearchPage {
    let mut order: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, Vec<&Json>> =
        std::collections::HashMap::new();
    for msg in messages {
        let thread_id = parse::thread_id_of(msg);
        if thread_id.is_empty() {
            continue;
        }
        if !groups.contains_key(&thread_id) {
            order.push(thread_id.clone());
        }
        groups.entry(thread_id).or_default().push(*msg);
    }
    let threads: Vec<ThreadSummary> = order
        .into_iter()
        .filter_map(|id| {
            groups
                .get(&id)
                .map(|items| parse::thread_summary(&id, items))
        })
        .collect();
    SearchPage {
        threads,
        next_page_token: doc
            .get("@odata.nextLink")
            .and_then(Json::as_str)
            .map(str::to_string),
    }
}

pub fn thread(service: &MailService, account: &Json, thread_id: &str) -> MailResult<ThreadView> {
    let client = Graph::client(service, account)?;
    let escaped = thread_id.replace('\'', "''");
    let filter = format!("conversationId eq '{escaped}'");
    let select = format!("{LIST_SELECT},internetMessageHeaders,body");
    let path = format!(
        "/me/messages?$filter={}&$top=50&$orderby={}&$select={}",
        util::url_encode(&filter),
        util::url_encode("receivedDateTime asc"),
        util::url_encode(&select)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    let messages = doc.get("value").and_then(Json::as_array).unwrap_or(&[]);
    if messages.is_empty() {
        return Err(MailError::not_found(
            "thread_not_found",
            format!("Microsoft 365 conversation {thread_id} was not found"),
        ));
    }
    let mut views = Vec::new();
    for msg in messages.iter().take(50) {
        let mut view = parse::message_view(msg, thread_id);
        if msg
            .get("hasAttachments")
            .and_then(Json::as_bool)
            .unwrap_or(false)
            && !view.id.is_empty()
            && let Ok(attachments) = fetch_attachments(&client, &view.id)
        {
            view.attachments = attachments;
        }
        views.push(view);
    }
    Ok(parse::thread_view(thread_id, views))
}

fn fetch_attachments(
    client: &Graph,
    message_id: &str,
) -> MailResult<Vec<super::super::types::AttachmentMeta>> {
    let path = format!(
        "/me/messages/{}/attachments?$select=id,name,contentType,size",
        util::url_encode(message_id)
    );
    let reply = http::ensure_ok(client.get(&path)?, "Microsoft 365")?;
    let doc = reply.json()?;
    Ok(parse::attachments(&Json::object(vec![(
        "attachments",
        doc.get("value").cloned().unwrap_or(Json::Array(Vec::new())),
    )])))
}

pub fn revoke(_account: &Json) -> Json {
    Json::object(vec![
        ("attempted", Json::from(false)),
        ("revoked", Json::from(false)),
        (
            "error",
            Json::string(
                "Microsoft 365 has no per-connection token revoke endpoint; local tokens were removed and the grant expires on its own",
            ),
        ),
    ])
}

#[cfg(test)]
mod tests;
