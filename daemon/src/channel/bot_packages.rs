//! C1 bot package routes: `/v1/bot-packages`.
//!
//! `review` verifies a file and describes it; nothing is created. Installing
//! takes the file and the digest the review returned, so what is installed
//! is exactly what was shown. Mutating routes take an `Idempotency-Key`; a
//! replayed key returns the first response. Agents that leave service with a
//! package are archived and stopped through the supervisor.

use std::net::TcpStream;
use std::sync::Arc;

use crate::bot_packages::{self, ExportRequest, Installed, Outcome, PackageError};
use crate::bots::lifecycle::AgentState;
use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;

use super::routes::{self, respond, respond_problem};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "bot-packages" {
        return None;
    }
    let method = request.method.as_str();
    let action = match (
        method,
        parts.len(),
        parts.get(2).copied(),
        parts.get(3).copied(),
    ) {
        ("GET", 2, _, _) => return Some(list(state, stream)),
        ("POST", 2, _, _) => Action::Install,
        ("POST", 3, Some("review"), _) => Action::Review,
        ("POST", 3, Some("export"), _) => Action::Export,
        ("POST", 4, Some(id), Some("update")) => Action::Update(id),
        ("DELETE", 3, Some(id), _) => Action::Remove(id),
        (_, 2..=4, _, _) => {
            return Some(fail(
                stream,
                405,
                "method_not_allowed",
                "method not allowed",
            ));
        }
        _ => return Some(fail(stream, 404, "not_found", "no such bot package route")),
    };
    Some(mutate(state, request, stream, action))
}

enum Action<'a> {
    Review,
    Install,
    Export,
    Update(&'a str),
    Remove(&'a str),
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let result = bot_packages::list(&state.app_data).and_then(|items| {
        items
            .iter()
            .map(|item| view(state, item))
            .collect::<Result<Vec<_>, _>>()
    });
    match result {
        Ok(items) => send(
            stream,
            200,
            &Json::object(vec![("packages", Json::Array(items))]),
        ),
        Err(error) => fail_package(stream, error),
    }
}

fn mutate(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    action: Action<'_>,
) -> Result<(), String> {
    let key = match &action {
        Action::Review => None,
        _ => match request
            .header("idempotency-key")
            .filter(|key| key.len() >= 8 && key.len() <= 200)
        {
            Some(key) => Some(format!("bot-packages:{key}")),
            None => {
                return fail(
                    stream,
                    400,
                    "idempotency_key_required",
                    "Idempotency-Key is required",
                );
            }
        },
    };
    let guard = super::lock(&state.bot_mutations);
    if let Some(saved) = key.as_deref().and_then(|key| replayed(state, key)) {
        drop(guard);
        return send_saved(stream, &saved);
    }
    let body = if request.body.iter().all(u8::is_ascii_whitespace) {
        Json::object(Vec::new())
    } else {
        match request.json() {
            Ok(body) => body,
            Err(error) => {
                drop(guard);
                return fail(stream, 400, "invalid_json", &error.to_string());
            }
        }
    };
    let reply = run(state, &action, &body);
    if let Ok((status, value)) = &reply
        && let Some(key) = key
        && let Ok(mut keys) = state.bot_keys.lock()
    {
        keys.insert(key, format!("{status} {value}"));
    }
    drop(guard);
    match reply {
        Ok((status, value)) => send(stream, status, &value),
        Err(error) => fail_package(stream, error),
    }
}

fn run(
    state: &Arc<ChannelState>,
    action: &Action<'_>,
    body: &Json,
) -> Result<(u16, Json), PackageError> {
    let credentials = routes::supervisor(state)
        .map_err(PackageError::internal)?
        .credentials();
    match action {
        Action::Review => {
            let package = field(body, "package")?;
            bot_packages::review(&state.app_data, credentials.as_ref(), package)
                .map(|value| (200, value))
        }
        Action::Export => export(state, credentials.as_ref(), body),
        Action::Install => install(state, body),
        Action::Update(id) => {
            let (installed, gone) = bot_packages::apply_update(&state.conversations, id)?;
            retire(state, &gone)?;
            Ok((200, result("updated", view(state, &installed)?)))
        }
        Action::Remove(id) => {
            let installed = bot_packages::remove(&state.conversations, id)?;
            retire(state, &installed.agent_ids)?;
            Ok((
                200,
                result("removed", bot_packages::registry_json(&installed)),
            ))
        }
    }
}

fn export(
    state: &Arc<ChannelState>,
    credentials: &dyn crate::provider::CredentialStore,
    body: &Json,
) -> Result<(u16, Json), PackageError> {
    let request = ExportRequest::from_json(body)?;
    let scrubber = routes::supervisor(state)
        .map_err(PackageError::internal)?
        .scrubber();
    let scrub = |value: &Json| scrubber.scrub_json(value);
    let (package, digest) = bot_packages::export(&state.app_data, credentials, &scrub, &request)?;
    Ok((
        200,
        Json::object(vec![("package", package), ("digest", Json::string(digest))]),
    ))
}

fn install(state: &Arc<ChannelState>, body: &Json) -> Result<(u16, Json), PackageError> {
    if body.as_object().is_some_and(|object| object.len() != 2) {
        return Err(PackageError::new(
            400,
            "invalid_install",
            "the body takes package and digest only",
        ));
    }
    let package = field(body, "package")?;
    let digest = field(body, "digest")?
        .as_str()
        .ok_or_else(|| PackageError::new(400, "invalid_install", "digest must be text"))?;
    match bot_packages::install(&state.conversations, package, digest)? {
        Outcome::Installed(installed) => Ok((201, result("installed", view(state, &installed)?))),
        Outcome::UpdateOffered { installed, .. } => {
            Ok((202, result("update_offered", view(state, &installed)?)))
        }
    }
}

/// The installed record plus the version waiting to be accepted, if any.
fn view(state: &Arc<ChannelState>, installed: &Installed) -> Result<Json, PackageError> {
    let pending = bot_packages::pending_version(&state.app_data, &installed.package_id)?;
    let Json::Object(mut entries) = bot_packages::registry_json(installed) else {
        return Err(PackageError::internal(
            "the package record is not an object",
        ));
    };
    entries.push(("update_available".to_string(), Json::from(pending)));
    Ok(Json::Object(entries))
}

fn retire(state: &Arc<ChannelState>, agent_ids: &[String]) -> Result<(), PackageError> {
    for id in agent_ids {
        match crate::agents::set_state(&state.app_data, id, AgentState::Archived) {
            Ok(_) => {}
            Err(error) if error.code == "unknown_bot" => continue,
            Err(error) => return Err(PackageError::new(500, "internal_error", error.message)),
        }
        routes::supervisor(state)
            .map_err(PackageError::internal)?
            .retire_agent(id)
            .map_err(|error| PackageError::new(502, "backend_error", error.to_string()))?;
    }
    Ok(())
}

fn result(status: &str, package: Json) -> Json {
    Json::object(vec![("status", Json::string(status)), ("package", package)])
}

fn field<'a>(body: &'a Json, key: &str) -> Result<&'a Json, PackageError> {
    body.get(key)
        .ok_or_else(|| PackageError::new(400, "invalid_body", format!("{key} is required")))
}

fn replayed(state: &Arc<ChannelState>, key: &str) -> Option<String> {
    state.bot_keys.lock().ok()?.get(key).cloned()
}

fn send_saved(stream: &mut TcpStream, saved: &str) -> Result<(), String> {
    let (status, text) = saved.split_once(' ').unwrap_or(("500", "{}"));
    let value = crate::json::parse(text).map_err(|error| error.to_string())?;
    send(stream, status.parse().unwrap_or(500), &value)
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}

fn fail(stream: &mut TcpStream, status: u16, code: &str, message: &str) -> Result<(), String> {
    respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}

fn fail_package(stream: &mut TcpStream, error: PackageError) -> Result<(), String> {
    fail(stream, error.status, error.code, &error.message)
}
