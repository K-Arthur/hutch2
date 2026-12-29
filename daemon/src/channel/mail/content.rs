//! Mail search and thread reading routes.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::mail::types::{MailError, SearchQuery};

use super::super::ChannelState;
use super::super::http;
use super::{parse_body, parse_id, respond_result};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    Some(match (request.method.as_str(), rest) {
        ("POST", ["search"]) => search(state, request, stream),
        ("GET", ["threads", id]) => thread(state, id, request, stream),
        _ => return None,
    })
}

fn parse_search(body: &Json) -> Result<(Option<String>, SearchQuery), MailError> {
    crate::mail::util::reject_unknown(
        body,
        &[
            "account_id",
            "query",
            "folder",
            "label",
            "unread",
            "important",
            "limit",
            "page_token",
        ],
        "search",
    )?;
    let account_id = crate::mail::util::optional_text(body, "account_id", "search")?;
    let query = crate::mail::util::optional_text(body, "query", "search")?.unwrap_or_default();
    let folder = crate::mail::util::optional_text(body, "folder", "search")?;
    let label = crate::mail::util::optional_text(body, "label", "search")?;
    let unread = crate::mail::util::optional_bool(body, "unread", "search")?.unwrap_or(false);
    let important = crate::mail::util::optional_bool(body, "important", "search")?.unwrap_or(false);
    let limit = match body.get("limit") {
        None | Some(Json::Null) => 20u32,
        Some(value) => value
            .as_u64()
            .ok_or_else(|| MailError::bad_request("limit must be an integer"))?
            as u32,
    };
    if !(1..=25).contains(&limit) {
        return Err(MailError::bad_request("limit must be between 1 and 25"));
    }
    let page_token = crate::mail::util::optional_text(body, "page_token", "search")?;
    Ok((
        account_id,
        SearchQuery {
            query,
            folder,
            label,
            unread,
            important,
            limit,
            page_token,
        },
    ))
}

fn require_readable(account: &Json, capability: &str) -> Result<(), MailError> {
    let status = account.get("status").and_then(Json::as_str).unwrap_or("");
    if status == "disconnected" {
        return Err(MailError::conflict(
            "account_disconnected",
            "this account is disconnected; reconnect it first",
        ));
    }
    if status == "expired" {
        return Err(MailError::conflict(
            "account_expired",
            "this account needs to reconnect before reading mail",
        ));
    }
    if status == "checking" {
        return Err(MailError::conflict(
            "account_not_connected",
            "finish connecting this account first",
        ));
    }
    let enabled = account
        .get("capabilities")
        .and_then(|caps| caps.get(capability))
        .and_then(Json::as_bool)
        .unwrap_or(false);
    if !enabled {
        return Err(MailError::conflict(
            "permission_denied",
            format!(
                "this account does not have the {capability} capability; reconnect with the required permission"
            ),
        ));
    }
    Ok(())
}

fn search(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let (account_id, query) = match parse_search(&body) {
        Ok(parsed) => parsed,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    match account_id {
        Some(id) => respond_result(stream, 200, search_one(state, &id, &query)),
        None => respond_result(stream, 200, search_all(state, &query)),
    }
}

fn search_one(state: &Arc<ChannelState>, id: &str, query: &SearchQuery) -> Result<Json, MailError> {
    let account = crate::mail::accounts::find(&state.mail, id)?;
    require_readable(&account, "search")?;
    let page = crate::mail::providers::search(&state.mail, &account, query)?;
    Ok(Json::object(vec![
        ("account_id", Json::string(id)),
        (
            "threads",
            Json::Array(
                page.threads
                    .iter()
                    .map(|thread| thread.to_json(id))
                    .collect(),
            ),
        ),
        ("next_page_token", Json::from(page.next_page_token)),
        ("errors", Json::Array(Vec::new())),
    ]))
}

fn search_all(state: &Arc<ChannelState>, query: &SearchQuery) -> Result<Json, MailError> {
    let accounts = crate::mail::accounts::load_doc(&state.mail)?.0;
    let token_map = decode_page_map(query.page_token.as_deref());
    let single_raw = token_map.is_none() && query.page_token.is_some() && accounts.len() == 1;
    let mut out = SearchAccumulator::default();
    for account in accounts.iter().take(10) {
        search_account_into(
            state,
            account,
            query,
            token_map.as_ref(),
            single_raw,
            &mut out,
        );
    }
    if out.searched == 0 {
        return Err(MailError::conflict(
            "no_connected_accounts",
            "connect an email account before searching mail",
        ));
    }
    if out.threads.is_empty() && out.errors.len() == out.searched {
        return Err(MailError::new(
            502,
            "mail_search_failed",
            "every connected account failed to answer the search",
        ));
    }
    out.threads.sort_by(|left, right| {
        let left = crate::mail::util::str_field(left, "last_message_at");
        let right = crate::mail::util::str_field(right, "last_message_at");
        right.cmp(left)
    });
    let next = page_token_json(&out.tokens, false);
    Ok(Json::object(vec![
        ("threads", Json::Array(out.threads)),
        ("next_page_token", next),
        ("errors", Json::Array(out.errors)),
    ]))
}

#[derive(Default)]
struct SearchAccumulator {
    threads: Vec<Json>,
    errors: Vec<Json>,
    tokens: Vec<(String, String)>,
    searched: usize,
}

fn search_account_into(
    state: &Arc<ChannelState>,
    account: &Json,
    query: &SearchQuery,
    token_map: Option<&std::collections::HashMap<String, String>>,
    single_raw: bool,
    out: &mut SearchAccumulator,
) {
    let id = crate::mail::util::str_field(account, "id");
    if require_readable(account, "search").is_err() {
        return;
    }
    let mut per_account = query.clone();
    per_account.page_token = match token_map {
        Some(map) => map.get(id).cloned(),
        None if single_raw => query.page_token.clone(),
        None => None,
    };
    out.searched += 1;
    match crate::mail::providers::search(&state.mail, account, &per_account) {
        Ok(page) => {
            if let Some(token) = page.next_page_token {
                out.tokens.push((id.to_string(), token));
            }
            out.threads
                .extend(page.threads.iter().map(|thread| thread.to_json(id)));
        }
        Err(error) => out.errors.push(Json::object(vec![
            ("account_id", Json::string(id)),
            ("code", Json::string(&error.code)),
            ("message", Json::string(&error.message)),
            ("retryable", Json::from(error.retryable)),
        ])),
    }
}

fn page_token_json(tokens: &[(String, String)], single: bool) -> Json {
    if tokens.is_empty() {
        Json::Null
    } else if tokens.len() == 1 && single {
        Json::string(&tokens[0].1)
    } else {
        Json::string(encode_page_map(tokens))
    }
}

fn encode_page_map(tokens: &[(String, String)]) -> String {
    let mut entries = Vec::new();
    for (account, token) in tokens {
        entries.push((account.clone(), Json::string(token)));
    }
    Json::Object(entries).to_string()
}

fn decode_page_map(token: Option<&str>) -> Option<std::collections::HashMap<String, String>> {
    let token = token?;
    if token.as_bytes().first() != Some(&0x7b) {
        return None;
    }
    let value = crate::json::parse(token).ok()?;
    let object = value.as_object()?;
    let mut map = std::collections::HashMap::new();
    for (key, value) in object {
        if let Some(text) = value.as_str() {
            map.insert(key.clone(), text.to_string());
        }
    }
    Some(map)
}

fn thread(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_id(id, "thread_not_found", "thread") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let Some(account_id) = request.query_value("account_id") else {
        return respond_result(
            stream,
            400,
            Err(MailError::bad_request(
                "account_id is required to read a thread",
            )),
        );
    };
    let account = match crate::mail::accounts::find(&state.mail, account_id) {
        Ok(account) => account,
        Err(error) => return respond_result(stream, error.status, Err(error)),
    };
    if let Err(error) = require_readable(&account, "read") {
        return respond_result(stream, error.status, Err(error));
    }
    let folder = request.query_value("folder");
    let result = crate::mail::providers::thread(&state.mail, &account, id, folder)
        .map(|view| view.to_json(account_id));
    respond_result(stream, 200, result)
}
