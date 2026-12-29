//! `/v1/plugins`: whether the engine has ZeroClaw's plugin host, a registry
//! the person names, the publisher keys the person trusts, and install,
//! check, list and remove through ZeroClaw's own plugin commands. Without a
//! host those answer `409 plugin_host_unavailable`. `update` is not built yet
//! (ZeroClaw asks for each new authority to be accepted) and answers `501`.

use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;

use crate::json::Json;
use crate::plugins::host::{self, HostStatus, Reason};
use crate::plugins::ops::{self, Engine, InstallRequest, Refused};
use crate::plugins::trust;
use crate::supervisor::Pin;

use super::http::Request;
use super::problem::Problem;
use super::{ChannelState, routes};

type Outcome = Result<(u16, Json), Refused>;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    let app = match super::skills::app_data(state) {
        Ok(app) => app,
        Err(problem) => {
            routes::respond_problem(stream, 503, problem);
            return Ok(());
        }
    };
    let method = request.method.as_str();
    let outcome = match (method, &parts[2..]) {
        ("GET", ["trust"]) => Ok((200, trust::to_json(&trust::load(&app)))),
        ("POST", ["trust"]) => add_trust(state, request, &app),
        ("DELETE", ["trust", key]) => remove_trust(state, &app, key),
        _ => with_host(state, request, stream, parts, &app),
    };
    match outcome {
        Ok((status, view)) => routes::respond(stream, status, &view),
        Err(refused) if refused.code == "answered" => {}
        Err(refused) => {
            let problem = Problem::new(refused.code, refused.message);
            routes::respond_problem(stream, refused.status, problem);
        }
    }
    Ok(())
}

fn with_host(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
    app: &Path,
) -> Outcome {
    let (host, engine) = host_status(state);
    let method = request.method.as_str();
    let needs_host = matches!(
        (method, &parts[2..]),
        ("GET", []) | ("POST", ["install"]) | ("POST", [_, "verify" | "update"]) | ("DELETE", [_])
    );
    match (method, &parts[2..]) {
        ("GET", ["host"]) => return Ok((200, host.to_json())),
        ("POST", ["catalog"]) => return catalog(request, &host),
        _ if !needs_host => return Err(refused(404, "not_found", "no such plugin route")),
        _ => {}
    }
    let Some(engine) = engine.filter(|_| host.available) else {
        let reason = host.reason.clone().unwrap_or(Reason::ProbeFailed);
        let problem =
            Problem::new("plugin_host_unavailable", reason.message()).with_details(host.to_json());
        routes::respond_problem(stream, 409, problem);
        return Err(refused(0, "answered", ""));
    };
    match (method, &parts[2..]) {
        ("GET", []) => ops::list(&engine, app).map(|v| (200, v)),
        ("POST", ["install"]) => install(request, &engine, app),
        ("POST", [name, "verify"]) => ops::verify(&engine, app, name).map(|v| (200, v)),
        ("DELETE", [name]) => ops::remove(&engine, app, name).map(|v| (200, v)),
        _ => Err(refused(
            501,
            "plugin_update_not_built",
            "updating a plugin is not built yet; remove it and install the new version",
        )),
    }
}

fn refused(status: u16, code: &'static str, message: &str) -> Refused {
    Refused {
        status,
        code,
        message: message.to_string(),
    }
}

fn host_status(state: &Arc<ChannelState>) -> (HostStatus, Option<Engine>) {
    let engine = routes::supervisor(state)
        .ok()
        .and_then(|supervisor| supervisor.engine().ok());
    match engine {
        Some((binary, pin, config_dir)) => {
            let status = host::probe(&binary, &pin, &config_dir);
            (status, Some(Engine { binary, config_dir }))
        }
        None => {
            let pin = Pin::zeroclaw_spike();
            let status = HostStatus {
                available: false,
                reason: Some(Reason::EngineMissing),
                version: pin.version,
                commit: pin.commit,
            };
            (status, None)
        }
    }
}

fn body(request: &Request) -> Result<Json, Refused> {
    request
        .json()
        .map_err(|error| refused(400, "invalid_json", &error.to_string()))
}

fn text(body: &Json, key: &str) -> String {
    body.get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn catalog(request: &Request, host: &HostStatus) -> Outcome {
    let registry = text(&body(request)?, "registry");
    if registry.is_empty() {
        return Err(refused(
            400,
            "bad_request",
            "registry (an https URL) is required",
        ));
    }
    crate::plugins::catalog::browse(&registry, host)
        .map(|view| (200, view))
        .map_err(|error| refused(502, "fetch_failed", &error))
}

fn install(request: &Request, engine: &Engine, app: &Path) -> Outcome {
    let body = body(request)?;
    let (registry, name, version, digest) = (
        text(&body, "registry"),
        text(&body, "name"),
        text(&body, "version"),
        text(&body, "digest"),
    );
    if registry.is_empty() || name.is_empty() || version.is_empty() || digest.is_empty() {
        return Err(refused(
            400,
            "bad_request",
            "registry, name, version and digest are required",
        ));
    }
    let request = InstallRequest {
        registry: &registry,
        name: &name,
        version: &version,
        digest: &digest,
    };
    ops::install(engine, app, &request).map(|v| (201, v))
}

fn sync(state: &Arc<ChannelState>, app: &Path) {
    let engine = routes::supervisor(state).ok().and_then(|s| s.engine().ok());
    if let Some((_, _, config_dir)) = engine {
        let _ = ops::sync_config(&config_dir, &trust::public_keys(app));
    }
}

fn add_trust(state: &Arc<ChannelState>, request: &Request, app: &Path) -> Outcome {
    let body = body(request)?;
    let keys = trust::add(app, &text(&body, "publisher_key"), &text(&body, "label"))
        .map_err(|error| refused(400, "bad_request", &error))?;
    sync(state, app);
    Ok((200, trust::to_json(&keys)))
}

fn remove_trust(state: &Arc<ChannelState>, app: &Path, key: &str) -> Outcome {
    let keys = trust::remove(app, key).map_err(|error| refused(400, "bad_request", &error))?;
    sync(state, app);
    Ok((200, trust::to_json(&keys)))
}
