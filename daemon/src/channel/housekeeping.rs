//! `GET /v1/housekeeping/routes`: the one daemon-side read that names each
//! effective housekeeping step's provider, model and shared run budget policy.

use std::net::TcpStream;
use std::sync::Arc;

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/housekeeping/routes"),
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
                "housekeeping_config_unavailable",
                "cannot derive the app-data directory from the store path",
            ),
        );
        return Ok(());
    };
    let config = match state.config_cache.loaded(app_data) {
        Ok(config) => config,
        Err(error) => {
            routes::respond_problem(
                stream,
                502,
                Problem::new("housekeeping_config_unavailable", error),
            );
            return Ok(());
        }
    };
    let policy = state.policy.files();
    let view = crate::provider::housekeeping::routes_json(&config, &policy, &store);
    routes::respond(stream, 200, &view);
    Ok(())
}
