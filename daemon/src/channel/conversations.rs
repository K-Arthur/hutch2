//! C1 conversation routes under `/v1/conversations`.
//!
//! Every mutating route takes an `Idempotency-Key`; a replayed key answers
//! with what the first request produced. The local user owns every
//! conversation; channel peers never reach these routes, they post only
//! through their channel into their own conversation.

use std::net::TcpStream;
use std::sync::Arc;

use crate::conversations::{
    ConversationError, CreateRequest, PostRequest, conversation_json, events, message_json,
};
use crate::json::{self, Json};

use super::conversation_body::{reject_unknown, text};
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};
use super::{ChannelState, lock};

const PAGE_DEFAULT: u32 = 50;
const PAGE_MAX: u32 = 200;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "conversations" {
        return None;
    }
    if let Some(done) = super::conversation_handoff::nested(state, request, stream, parts) {
        return Some(done);
    }
    let method = request.method.as_str();
    Some(match (method, parts.len(), parts.get(3).copied()) {
        ("GET", 2, _) => list(state, request, stream),
        ("POST", 2, _) => idempotent(state, request, stream, "create", |body| create(state, body)),
        ("POST", 3, _) if parts[2] == "import" => {
            idempotent(state, request, stream, "import", |body| {
                super::conversation_import::import(state, body)
            })
        }
        ("GET", 3, _) => answer(
            stream,
            200,
            state
                .conversations
                .get(parts[2])
                .map(|m| conversation_json(&m)),
        ),
        ("PATCH", 3, _) => idempotent(state, request, stream, "patch", |body| {
            patch(state, parts[2], body)
        }),
        ("GET", 4, Some("messages")) => messages(state, request, stream, parts[2]),
        ("POST", 4, Some("messages")) => idempotent(state, request, stream, "post", |body| {
            post(state, parts[2], body)
        }),
        ("POST", 4, Some("cancel")) => cancel(state, stream, parts[2]),
        ("GET", 4, Some("events")) => {
            super::conversation_events::stream(state, request, stream, parts[2])
        }
        (_, 2..=4, _) => {
            respond_problem(
                stream,
                405,
                Problem::new("method_not_allowed", "method not allowed"),
            );
            Ok(())
        }
        _ => {
            respond_problem(stream, 404, Problem::new("not_found", "route not found"));
            Ok(())
        }
    })
}

pub(super) type Outcome = Result<(u16, Json), ConversationError>;

pub(super) fn idempotent(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    scope: &str,
    action: impl FnOnce(&Json) -> Outcome,
) -> Result<(), String> {
    let Some(key) = request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8 && key.len() <= 200)
        .map(|key| format!("conversations:{scope}:{key}"))
    else {
        respond_problem(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
        return Ok(());
    };
    let reply = {
        let _guard = lock(&state.conversation_mutations);
        if let Some(saved) = lock(&state.idempotency).get(&key).cloned()
            && let Ok(value) = json::parse(&saved)
        {
            let status = value.get("status").and_then(Json::as_u64).unwrap_or(200) as u16;
            Ok((status, value.get("body").unwrap_or(&Json::Null).clone()))
        } else {
            match request.json() {
                Ok(body) => match action(&body) {
                    Ok((status, value)) => {
                        let saved = Json::object(vec![
                            ("status", Json::from(status)),
                            ("body", value.clone()),
                        ]);
                        lock(&state.idempotency).insert(key, saved.to_string());
                        Ok((status, value))
                    }
                    Err(error) => Err(error),
                },
                Err(error) => Err(ConversationError::new(
                    400,
                    "invalid_json",
                    error.to_string(),
                )),
            }
        }
    };
    match reply {
        Ok((status, value)) => respond(stream, status, &value),
        Err(error) => problem(stream, error),
    }
    Ok(())
}

fn create(state: &Arc<ChannelState>, body: &Json) -> Outcome {
    reject_unknown(
        body,
        &[
            "kind",
            "agent_id",
            "lead_agent_id",
            "member_ids",
            "mention_rule",
            "title",
        ],
    )?;
    let kind = body.get("kind").and_then(Json::as_str).unwrap_or("dm");
    if kind != "dm" && kind != "group" {
        return Err(ConversationError::new(
            400,
            "unsupported_kind",
            "clients create dm and group conversations; routine and channel conversations are made by Hutch",
        ));
    }
    let agent_id = match kind {
        "group" => text(body, "lead_agent_id")?.ok_or_else(|| {
            ConversationError::new(400, "lead_required", "a group needs lead_agent_id")
        })?,
        _ => {
            text(body, "agent_id")?.unwrap_or_else(|| crate::bots::config::MAIN_BOT_ID.to_string())
        }
    };
    let members = match kind {
        "group" => super::conversation_groups::member_ids(body)?,
        _ => Vec::new(),
    };
    let meta = state.conversations.create(CreateRequest {
        kind: kind.to_string(),
        agent_id,
        title: text(body, "title")?,
        key: None,
        peer: None,
        members,
        mention_rule: text(body, "mention_rule")?,
    })?;
    Ok((201, conversation_json(&meta)))
}

fn patch(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    let fields = body.as_object().map(|object| object.len()).unwrap_or(0);
    if fields != 1 {
        return Err(ConversationError::new(
            400,
            "invalid_patch",
            "change one of title, archived, lead_agent_id or mention_rule at a time",
        ));
    }
    let meta = if let Some(title) = text(body, "title")? {
        state.conversations.rename(id, &title)?
    } else if let Some(archived) = body.get("archived").and_then(Json::as_bool) {
        state.conversations.set_archived(id, archived)?
    } else if let Some(lead) = text(body, "lead_agent_id")? {
        state.conversations.set_lead(id, &lead)?
    } else if let Some(rule) = text(body, "mention_rule")? {
        state.conversations.set_mention_rule(id, &rule)?
    } else {
        return Err(ConversationError::new(
            400,
            "invalid_patch",
            "title, lead_agent_id and mention_rule are strings and archived a boolean",
        ));
    };
    Ok((200, conversation_json(&meta)))
}

fn post(state: &Arc<ChannelState>, id: &str, body: &Json) -> Outcome {
    reject_unknown(body, &["text", "in_reply_to"])?;
    let Some(text_value) = text(body, "text")? else {
        return Err(ConversationError::new(
            400,
            "empty_message",
            "a message needs text",
        ));
    };
    let posted = state.conversations.post(
        id,
        PostRequest {
            author_kind: "user",
            author_id: None,
            text: text_value,
            prompt: None,
            in_reply_to: text(body, "in_reply_to")?,
            deadline: None,
            extras: Default::default(),
        },
    )?;
    let turns = posted
        .turns
        .iter()
        .map(|(turn_id, agent_id)| {
            Json::object(vec![
                ("turn_id", Json::string(turn_id)),
                ("agent_id", Json::string(agent_id)),
            ])
        })
        .collect();
    Ok((
        202,
        Json::object(vec![
            ("conversation_id", Json::string(id)),
            ("message_id", Json::string(&posted.message_id)),
            ("turns", Json::Array(turns)),
        ]),
    ))
}

fn list(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (limit, offset) = match page(request) {
        Ok(page) => page,
        Err(message) => return bad_query(stream, message),
    };
    let archived = request.query_value("archived").unwrap_or("false");
    let kind = request.query_value("kind");
    let agent = request.query_value("agent_id");
    let metas = match state.store.conversations() {
        Ok(metas) => metas,
        Err(error) => return problem_ok(stream, crate::conversations::store_error(error)),
    };
    let matching: Vec<Json> = metas
        .iter()
        .filter(|meta| archived == "all" || meta.archived == (archived == "true"))
        .filter(|meta| kind.is_none_or(|kind| meta.kind == kind))
        .filter(|meta| agent.is_none_or(|agent| meta.agents().iter().any(|id| id == agent)))
        .skip(offset)
        .take(limit + 1)
        .map(conversation_json)
        .collect();
    let next = (matching.len() > limit).then(|| (offset + limit).to_string());
    let items = matching.into_iter().take(limit).collect();
    respond(
        stream,
        200,
        &Json::object(vec![
            ("items", Json::Array(items)),
            ("next_cursor", Json::from(next)),
        ]),
    );
    Ok(())
}

fn messages(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    if let Err(error) = state.conversations.get(id) {
        return problem_ok(stream, error);
    }
    let (limit, _) = match page(request) {
        Ok(page) => page,
        Err(message) => return bad_query(stream, message),
    };
    let after = match request.query_u32("after", 0) {
        Ok(after) => u64::from(after),
        Err(message) => return bad_query(stream, message),
    };
    let records = match state.store.conversation_events(id, after, usize::MAX) {
        Ok(records) => records,
        Err(error) => return problem_ok(stream, crate::conversations::store_error(error)),
    };
    let mut items: Vec<Json> = Vec::new();
    let mut last = after;
    for record in &records {
        if items.len() == limit {
            break;
        }
        last = events::conv_seq(record);
        if let Some(message) = message_json(record) {
            items.push(message);
        }
    }
    let more = records.iter().any(|record| {
        events::conv_seq(record) > last
            && record.get("type").and_then(Json::as_str) == Some("message.posted")
    });
    let next = if more { Json::from(last) } else { Json::Null };
    respond(
        stream,
        200,
        &Json::object(vec![("items", Json::Array(items)), ("next_after", next)]),
    );
    Ok(())
}

fn cancel(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), String> {
    match state.conversations.cancel(id) {
        Ok((runs, turns)) => {
            let list = |items: Vec<String>| Json::Array(items.iter().map(Json::string).collect());
            respond(
                stream,
                202,
                &Json::object(vec![
                    ("cancelling_runs", list(runs)),
                    ("dropped_turns", list(turns)),
                ]),
            );
            Ok(())
        }
        Err(error) => problem_ok(stream, error),
    }
}

fn page(request: &Request) -> Result<(usize, usize), String> {
    let limit = request.query_u32("limit", PAGE_DEFAULT)?;
    if limit == 0 || limit > PAGE_MAX {
        return Err(format!("limit must be 1 to {PAGE_MAX}"));
    }
    let offset = match request.query_value("cursor") {
        Some(cursor) => cursor
            .parse::<usize>()
            .map_err(|_| "cursor is not one this list gave".to_string())?,
        None => 0,
    };
    Ok((limit as usize, offset))
}

pub(super) fn answer(
    stream: &mut TcpStream,
    status: u16,
    outcome: Result<Json, ConversationError>,
) -> Result<(), String> {
    match outcome {
        Ok(value) => respond(stream, status, &value),
        Err(error) => problem(stream, error),
    }
    Ok(())
}

fn problem(stream: &mut TcpStream, error: ConversationError) {
    let retryable = error.status == 429 || error.status >= 500;
    respond_problem(
        stream,
        error.status,
        Problem::new(error.code, error.message).retryable(retryable),
    );
}

pub(super) fn problem_ok(stream: &mut TcpStream, error: ConversationError) -> Result<(), String> {
    problem(stream, error);
    Ok(())
}

pub(super) fn bad_query(stream: &mut TcpStream, message: String) -> Result<(), String> {
    respond_problem(stream, 400, Problem::new("bad_query", message));
    Ok(())
}
