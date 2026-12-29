//! `/v1/vault` administration routes: verification, key rotation, audit view
//! and run-scoped capability handles. No route resolves or returns plaintext.

use std::net::TcpStream;
use std::sync::Arc;

use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;
use crate::vault::Principal;

use super::vault::{
    optional_string, required_string, respond_invalid_json, respond_json_result,
    respond_vault_error, with_vault,
};
use super::{respond, respond_problem};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    let rest = &parts[2..];
    match (method, rest) {
        ("POST", ["verify"]) => Some(with_vault(state, stream, |vault, stream| {
            respond_json_result(stream, vault.verify(&Principal::User), 200)
        })),
        ("POST", ["rotate"]) => Some(with_vault(state, stream, |vault, stream| {
            respond_json_result(stream, vault.rewrap(&Principal::User), 200)
        })),
        ("POST", ["reload-keys"]) => Some(with_vault(state, stream, |vault, stream| {
            respond_json_result(stream, vault.reload_keys(), 200)
        })),
        ("GET", ["audit"]) => Some(with_vault(state, stream, |vault, stream| {
            respond_json_result(stream, vault.audit_view(&Principal::User), 200)
        })),
        ("GET", ["capabilities"]) => Some(with_vault(state, stream, |vault, stream| {
            respond(stream, 200, &vault.capabilities_view());
            Ok(())
        })),
        ("POST", ["capabilities"]) => Some(mint(state, request, stream)),
        ("DELETE", ["capabilities", id]) => Some(revoke_one(state, id, stream)),
        ("POST", ["capabilities", "revoke-run"]) => Some(revoke_run(state, request, stream)),
        ("POST", ["capabilities", "revoke-bot"]) => Some(revoke_bot(state, request, stream)),
        ("POST", ["capabilities", "revoke-all"]) => Some(revoke_all(state, stream)),
        _ => None,
    }
}

fn mint(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(_) => return respond_invalid_json(stream),
    };
    let (principal, refs, ttl, label) = match parse_mint(&body) {
        Ok(parsed) => parsed,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    with_vault(state, stream, |vault, stream| {
        match vault.mint_capability(principal, &refs, ttl, label.as_deref()) {
            Ok(capability) => {
                respond(
                    stream,
                    201,
                    &Json::object(vec![("capability", capability_json(&capability))]),
                );
                Ok(())
            }
            Err(error) => respond_vault_error(stream, error),
        }
    })
}

fn capability_json(capability: &crate::vault::Capability) -> Json {
    let mut entries = vec![
        ("id", Json::string(&capability.id)),
        ("principal", Json::string(capability.principal.actor())),
        (
            "allowed_refs",
            Json::Array(capability.allowed_refs.iter().map(Json::string).collect()),
        ),
        ("expires_at", Json::from(capability.expires_at)),
    ];
    if let Some(label) = &capability.label {
        entries.push(("label", Json::string(label)));
    }
    Json::object(entries)
}

fn parse_mint(body: &Json) -> Result<(Principal, Vec<String>, u64, Option<String>), Problem> {
    let principal = parse_principal(body)?;
    let refs = parse_refs(body)?;
    let ttl = body
        .get("ttl_seconds")
        .and_then(Json::as_u64)
        .ok_or_else(|| Problem::new("invalid_request", "ttl_seconds is required"))?;
    let label = optional_string(body, "label")?.map(str::to_string);
    Ok((principal, refs, ttl, label))
}

fn revoke_one(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        let revoked = vault.revoke_capability(id);
        respond(
            stream,
            200,
            &Json::object(vec![("revoked", Json::from(revoked))]),
        );
        Ok(())
    })
}

fn revoke_run(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(_) => return respond_invalid_json(stream),
    };
    let run_id = match required_string(&body, "run_id") {
        Ok(value) if !value.is_empty() => value.to_string(),
        _ => {
            respond_problem(
                stream,
                400,
                Problem::new("invalid_request", "run_id is required"),
            );
            return Ok(());
        }
    };
    with_vault(state, stream, |vault, stream| {
        let revoked = vault.revoke_run_capabilities(&run_id);
        respond(
            stream,
            200,
            &Json::object(vec![("revoked", Json::from(revoked))]),
        );
        Ok(())
    })
}

fn revoke_bot(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(_) => return respond_invalid_json(stream),
    };
    let bot_id = match required_string(&body, "bot_id") {
        Ok(value) if !value.is_empty() => value.to_string(),
        _ => {
            respond_problem(
                stream,
                400,
                Problem::new("invalid_request", "bot_id is required"),
            );
            return Ok(());
        }
    };
    with_vault(state, stream, |vault, stream| {
        let revoked = vault.revoke_bot_capabilities(&bot_id);
        respond(
            stream,
            200,
            &Json::object(vec![("revoked", Json::from(revoked))]),
        );
        Ok(())
    })
}

fn revoke_all(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    with_vault(state, stream, |vault, stream| {
        let revoked = vault.revoke_all_capabilities();
        respond(
            stream,
            200,
            &Json::object(vec![("revoked", Json::from(revoked))]),
        );
        Ok(())
    })
}

fn parse_principal(body: &Json) -> Result<Principal, Problem> {
    let principal = body
        .get("principal")
        .ok_or_else(|| Problem::new("invalid_request", "principal is required"))?;
    match required_string(principal, "kind")? {
        "bot" => Ok(Principal::Bot(
            required_string(principal, "bot_id")?.to_string(),
        )),
        "agent" => Ok(Principal::Agent {
            run_id: required_string(principal, "run_id")?.to_string(),
            bot_id: required_string(principal, "bot_id")?.to_string(),
        }),
        other => Err(Problem::new(
            "invalid_request",
            format!("unsupported capability principal {other}"),
        )),
    }
}

fn parse_refs(body: &Json) -> Result<Vec<String>, Problem> {
    let items = body
        .get("refs")
        .and_then(Json::as_array)
        .ok_or_else(|| Problem::new("invalid_request", "refs must be an array"))?;
    if items.is_empty() || items.len() > 64 {
        return Err(Problem::new(
            "invalid_request",
            "refs must contain 1-64 references",
        ));
    }
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| Problem::new("invalid_request", "refs must be strings"))
        })
        .collect()
}
