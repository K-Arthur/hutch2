//! `/v1/studio/{staging,settings}` handlers: the Instagram media-staging
//! bucket, the Creator Studio defaults and (in `oauth`) the platform
//! sign-in flows. Secrets are accepted on write and never returned.

use std::net::TcpStream;
use std::sync::Arc;

use super::{finish, parse_body, problem, report};
use crate::channel::{ChannelState, http};
use crate::studio::{oauth, settings, staging};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    let studio = &state.studio;
    match (request.method.as_str(), rest) {
        ("GET", ["staging"]) => finish(stream, 200, staging::view(studio)),
        ("PUT", ["staging"]) => with_body(request, stream, |body| staging::put(studio, body)),
        ("DELETE", ["staging"]) => finish(stream, 200, staging::remove(studio)),
        ("POST", ["staging", "test"]) => finish(stream, 200, staging::test(studio)),
        ("GET", ["settings"]) => finish(stream, 200, settings::view(studio)),
        ("PUT" | "PATCH", ["settings"]) => {
            with_body(request, stream, |body| settings::put(studio, body))
        }
        ("GET", ["oauth", "apps"]) => finish(stream, 200, oauth::list_apps(studio)),
        ("PUT", ["oauth", "apps", platform]) => with_body(request, stream, |body| {
            oauth::put_app(studio, platform, body)
        }),
        ("DELETE", ["oauth", "apps", platform]) => {
            finish(stream, 200, oauth::remove_app(studio, platform))
        }
        ("POST", ["oauth", platform, "start"]) => match parse_body(request, true) {
            Ok(body) => finish(stream, 201, oauth::start(studio, platform, &body)),
            Err(error) => report(stream, error),
        },
        ("GET", ["oauth", "attempts", id]) => finish(stream, 200, oauth::status(studio, id)),
        ("POST", ["oauth", "attempts", id, "cancel"]) => {
            finish(stream, 200, oauth::cancel(studio, id))
        }
        _ => problem(
            stream,
            405,
            "method_not_allowed",
            format!("method {} not allowed", request.method),
        ),
    }
}

fn with_body(
    request: &http::Request,
    stream: &mut TcpStream,
    handle: impl FnOnce(&crate::json::Json) -> Result<crate::json::Json, crate::studio::RouteError>,
) -> Result<(), String> {
    match parse_body(request, false) {
        Ok(body) => finish(stream, 200, handle(&body)),
        Err(error) => report(stream, error),
    }
}
