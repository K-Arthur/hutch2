//! `/v1/vault` routes: metadata, secret creation and rotation of stored
//! values. Values are write-only from the client's point of view: no route
//! returns plaintext. Routes are behind the channel bearer token.

use std::net::TcpStream;
use std::sync::Arc;

use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;
use crate::vault::{
    CreateInput, ExpiryUpdate, Grant, Owner, Principal, SecretKind, UpdateInput, Vault, VaultError,
};

use super::vault_admin;
use super::{respond, respond_problem};

pub(in crate::channel) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "vault" {
        return None;
    }
    Some(dispatch(state, request, stream, parts))
}

fn dispatch(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    match (request.method.as_str(), parts[2], parts.len()) {
        ("GET", "status", 3) => with_vault(state, stream, |vault, stream| {
            respond_json_result(stream, vault.status(), 200)
        }),
        ("GET", "records", 3) => list(state, stream),
        ("POST", "records", 3) => create(state, request, stream),
        ("GET", "records", 4) => get(state, parts[3], stream),
        ("PATCH", "records", 4) => update(state, parts[3], request, stream),
        ("DELETE", "records", 4) => delete(state, parts[3], stream),
        ("POST", "records", 5) if parts[4] == "revoke" => revoke(state, parts[3], stream),
        _ => match vault_admin::route(state, request, stream, parts) {
            Some(result) => result,
            None => {
                respond_problem(
                    stream,
                    404,
                    Problem::new("not_found", format!("no vault route for {}", request.path)),
                );
                Ok(())
            }
        },
    }
}

pub(super) fn vault_of(state: &Arc<ChannelState>) -> Result<Arc<Vault>, Problem> {
    state
        .vault
        .clone()
        .map_err(|message| Problem::new("vault_unavailable", message))
}

pub(super) fn with_vault(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    run: impl FnOnce(&Vault, &mut TcpStream) -> Result<(), String>,
) -> Result<(), String> {
    match vault_of(state) {
        Ok(vault) => run(&vault, stream),
        Err(problem) => {
            respond_problem(stream, 503, problem);
            Ok(())
        }
    }
}

pub(super) fn respond_json_result(
    stream: &mut TcpStream,
    result: Result<Json, VaultError>,
    status: u16,
) -> Result<(), String> {
    match result {
        Ok(value) => {
            respond(stream, status, &value);
            Ok(())
        }
        Err(error) => respond_vault_error(stream, error),
    }
}

pub(super) fn respond_vault_error(stream: &mut TcpStream, error: VaultError) -> Result<(), String> {
    respond_problem(
        stream,
        error.status(),
        Problem::new(error.code(), error.to_string()),
    );
    Ok(())
}

pub(super) fn respond_invalid_json(stream: &mut TcpStream) -> Result<(), String> {
    respond_problem(
        stream,
        400,
        Problem::new("invalid_json", "the request body must be valid JSON"),
    );
    Ok(())
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        match vault.list(&Principal::User) {
            Ok(records) => {
                respond(
                    stream,
                    200,
                    &Json::object(vec![("records", Json::array(records))]),
                );
                Ok(())
            }
            Err(error) => respond_vault_error(stream, error),
        }
    })
}

fn get(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        respond_json_result(stream, vault.get(&Principal::User, id), 200)
    })
}

fn create(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(_) => return respond_invalid_json(stream),
    };
    let input = match parse_create(&body) {
        Ok(input) => input,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    with_vault(state, stream, |vault, stream| {
        respond_json_result(stream, vault.create(&Principal::User, input), 201)
    })
}

fn update(
    state: &Arc<ChannelState>,
    id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(_) => return respond_invalid_json(stream),
    };
    let input = match parse_update(&body) {
        Ok(input) => input,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    with_vault(state, stream, |vault, stream| {
        respond_json_result(stream, vault.update(&Principal::User, id, input), 200)
    })
}

fn delete(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        respond_json_result(stream, vault.delete(&Principal::User, id), 200)
    })
}

fn revoke(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        respond_json_result(stream, vault.revoke(&Principal::User, id), 200)
    })
}

fn parse_create(body: &Json) -> Result<CreateInput, Problem> {
    let id = required_string(body, "id")?;
    let kind = SecretKind::parse(required_string(body, "kind")?)
        .map_err(|error| Problem::new("invalid_request", error.to_string()))?;
    let value = required_string(body, "value")?.to_string();
    let owner = match optional_string(body, "owner")? {
        Some(text) => Owner::parse(text)
            .map_err(|error| Problem::new("invalid_request", error.to_string()))?,
        None => Owner::User,
    };
    let label = optional_string(body, "label")?.map(str::to_string);
    let grants = parse_grants(body)?;
    let expires_at = match body.get("expires_at") {
        None | Some(Json::Null) => None,
        Some(value) => Some(value.as_u64().ok_or_else(|| {
            Problem::new(
                "invalid_request",
                "expires_at must be a unix seconds integer",
            )
        })?),
    };
    Ok(CreateInput {
        id: id.to_string(),
        owner,
        label,
        kind,
        grants,
        value,
        expires_at,
    })
}

fn parse_update(body: &Json) -> Result<UpdateInput, Problem> {
    let label = optional_string(body, "label")?.map(str::to_string);
    let value = optional_string(body, "value")?.map(str::to_string);
    let grants = match body.get("grants") {
        Some(Json::Null) | None => None,
        Some(_) => Some(parse_grants(body)?),
    };
    let expires_at = match body.get("expires_at") {
        None => ExpiryUpdate::Keep,
        Some(Json::Null) => ExpiryUpdate::Clear,
        Some(value) => ExpiryUpdate::Set(value.as_u64().ok_or_else(|| {
            Problem::new(
                "invalid_request",
                "expires_at must be a unix seconds integer or null",
            )
        })?),
    };
    Ok(UpdateInput {
        label,
        value,
        grants,
        expires_at,
    })
}

fn parse_grants(body: &Json) -> Result<Vec<Grant>, Problem> {
    let Some(value) = body.get("grants") else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| Problem::new("invalid_request", "grants must be an array of strings"))?;
    if items.len() > 64 {
        return Err(Problem::new("invalid_request", "too many grants"));
    }
    items
        .iter()
        .map(|item| {
            let text = item
                .as_str()
                .ok_or_else(|| Problem::new("invalid_request", "grants must be strings"))?;
            Grant::parse(text).map_err(|error| Problem::new("invalid_request", error.to_string()))
        })
        .collect()
}

pub(super) fn required_string<'a>(body: &'a Json, name: &str) -> Result<&'a str, Problem> {
    body.get(name)
        .and_then(Json::as_str)
        .ok_or_else(|| Problem::new("invalid_request", format!("{name} is required")))
}

pub(super) fn optional_string<'a>(body: &'a Json, name: &str) -> Result<Option<&'a str>, Problem> {
    match body.get(name) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| Problem::new("invalid_request", format!("{name} must be a string"))),
    }
}
