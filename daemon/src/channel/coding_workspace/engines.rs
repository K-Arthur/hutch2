//! `/v1/coding/engines` routes.

use std::net::TcpStream;
use std::sync::Arc;

use super::{fail_coding, method_not_allowed, not_found, respond};
use crate::channel::{ChannelState, http};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), ()> {
    if parts.len() == 3 {
        if request.method != "GET" {
            method_not_allowed(stream);
            return Ok(());
        }
        respond(stream, 200, &state.coding.workspace.engine_list());
        return Ok(());
    }
    if parts.len() == 5 && parts[4] == "probe" {
        if request.method != "POST" {
            method_not_allowed(stream);
            return Ok(());
        }
        let id = parts[3];
        match state.coding.workspace.probe_engine(id) {
            Ok(value) => respond(stream, 200, &value),
            Err(error) => fail_coding(stream, error),
        }
        return Ok(());
    }
    not_found(stream, &request.path);
    Ok(())
}
