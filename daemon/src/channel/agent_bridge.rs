//! `POST /v1/agent-bridge/rpc`: the daemon end of the agent tool bridge.
//!
//! This route is authenticated by the bridge's own credentials, never by the
//! daemon token: the relay ZeroClaw starts does not hold that token, and the
//! daemon token does not open this route.

use std::net::TcpStream;
use std::sync::Arc;

use crate::agent_bridge::{self, BridgeTool, Context, Origin, Runner};
use crate::json::Json;
use crate::media::MediaService;
use crate::studio::StudioService;

use super::{ChannelState, http};

pub(super) const PATH: &str = "/v1/agent-bridge/rpc";

struct Services {
    media: Arc<MediaService>,
    studio: Arc<StudioService>,
}

impl Runner for Services {
    fn run(&self, tool: &BridgeTool, arguments: &Json) -> Result<Json, (u16, String, String)> {
        match tool.origin {
            Origin::Media => self.media.call_tool(&tool.name, arguments),
            Origin::Studio => self.studio.call_tool(&tool.name, arguments),
        }
    }
}

pub(super) fn serve(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> std::io::Result<()> {
    if request.method != "POST" {
        return respond(stream, 405, None);
    }
    let bearer = request
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    let message = match request.json() {
        Ok(message) => message,
        Err(error) => {
            let body = Json::object(vec![("error", Json::string(error.to_string()))]);
            return respond(stream, 400, Some(&body));
        }
    };
    let services = Services {
        media: Arc::clone(&state.media),
        studio: Arc::clone(&state.studio),
    };
    let context = Context {
        registry: &state.agent_bridge,
        store: &state.store,
        gate: &state.agent_gate,
        catalog: agent_bridge::catalog(),
        runner: &services,
        app_data: &state.app_data,
    };
    let reply = agent_bridge::handle(&context, bearer, &message);
    respond(stream, reply.status, reply.body.as_ref())
}

fn respond(stream: &mut TcpStream, status: u16, body: Option<&Json>) -> std::io::Result<()> {
    match body {
        Some(body) => http::respond_json(stream, status, body),
        None => http::respond(stream, status, "application/json", b""),
    }
}
