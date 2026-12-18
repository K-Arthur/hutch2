use std::net::TcpStream;
use std::sync::Arc;

use crate::private::{preview_json, resolve_choice_from};

use super::problem::Problem;
use super::{ChannelState, http, routes};

/// The warning data a private surface reads before the first message: whether
/// the chosen model is local or cloud, the provider's name, and the plain
/// warning that a cloud provider sees the conversation.
pub(super) fn model(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/private/model"),
        );
        return Ok(());
    }
    let store = routes::store(state)?;
    let Some(app_data) = store
        .path()
        .parent()
        .and_then(|directory| directory.parent())
    else {
        routes::respond_problem(
            stream,
            502,
            Problem::new(
                "private_config_unavailable",
                "cannot derive the app-data directory from the store path",
            ),
        );
        return Ok(());
    };
    let bot_id = request.query_value("bot_id").unwrap_or("default");
    let model = request.query_value("model");
    let provider = request.query_value("provider");
    let config = match state.config_cache.loaded(app_data) {
        Ok(config) => config,
        Err(message) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("private_config_unavailable", message),
            );
            return Ok(());
        }
    };
    match resolve_choice_from(&config, bot_id, model, provider) {
        Ok(choice) => {
            routes::respond(stream, 200, &preview_json(&choice));
            Ok(())
        }
        Err(error) => {
            let status = if error.code == "private_config_unavailable" {
                502
            } else {
                400
            };
            routes::respond_problem(stream, status, Problem::new(error.code, error.message));
            Ok(())
        }
    }
}
