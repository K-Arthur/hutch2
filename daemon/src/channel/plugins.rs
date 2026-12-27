//! `/v1/plugins`: whether the engine has ZeroClaw's plugin host, a registry
//! the person names, and the steps that need the host. With the pinned
//! ZeroClaw 0.9.0 there is no host, so install, verify, list and remove
//! answer `409 plugin_host_unavailable`. A build that has the host still
//! answers `501 plugin_install_not_built`: Hutch does not drive ZeroClaw's
//! plugin commands until they are tested against that build.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::plugins::host::{self, HostStatus, Reason};
use crate::supervisor::Pin;

use super::http::Request;
use super::problem::Problem;
use super::{ChannelState, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    let host = host_status(state);
    let method = request.method.as_str();
    match (method, &parts[2..]) {
        ("GET", ["host"]) => routes::respond(stream, 200, &host.to_json()),
        ("POST", ["catalog"]) => catalog(request, stream, &host),
        ("GET", [])
        | ("POST", ["install"])
        | ("POST", [_, "verify"])
        | ("POST", [_, "update"])
        | ("DELETE", [_]) => needs_host(stream, &host),
        _ => routes::respond_problem(
            stream,
            404,
            Problem::new("not_found", "no such plugin route"),
        ),
    }
    Ok(())
}

fn host_status(state: &Arc<ChannelState>) -> HostStatus {
    let engine = routes::supervisor(state)
        .ok()
        .and_then(|supervisor| supervisor.engine().ok());
    match engine {
        Some((binary, pin, config_dir)) => host::probe(&binary, &pin, &config_dir),
        None => {
            let pin = Pin::zeroclaw_spike();
            HostStatus {
                available: false,
                reason: Some(Reason::EngineMissing),
                version: pin.version,
                commit: pin.commit,
            }
        }
    }
}

fn needs_host(stream: &mut TcpStream, host: &HostStatus) {
    let problem = match &host.reason {
        Some(reason) => {
            Problem::new("plugin_host_unavailable", reason.message()).with_details(host.to_json())
        }
        None => Problem::new(
            "plugin_install_not_built",
            "this engine has a plugin host, but Hutch does not drive it yet",
        )
        .with_details(host.to_json()),
    };
    let status = if host.available { 501 } else { 409 };
    routes::respond_problem(stream, status, problem);
}

fn catalog(request: &Request, stream: &mut TcpStream, host: &HostStatus) {
    let registry = request.json().ok().and_then(|body| {
        body.get("registry")
            .and_then(Json::as_str)
            .map(str::to_string)
    });
    let Some(registry) = registry else {
        let problem = Problem::new("bad_request", "registry (an https URL) is required");
        return routes::respond_problem(stream, 400, problem);
    };
    match crate::plugins::catalog::browse(&registry, host) {
        Ok(view) => routes::respond(stream, 200, &view),
        Err(error) => routes::respond_problem(stream, 502, Problem::new("fetch_failed", error)),
    }
}
