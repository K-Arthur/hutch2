//! The computer use routes (C1 1.17.0) Settings · Computer use calls. Every
//! change carries an Idempotency-Key, so a retried keypress replays.

use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Assistant ids are bot-style ids; anything else never reaches a URL path.
fn agent_path(id: &str, prefix: &str, suffix: &str) -> Result<String, Problem> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        Ok(format!("{prefix}{id}{suffix}"))
    } else {
        Err(Problem::new(
            0,
            "invalid_agent_id",
            format!("{id:?} is not an agent id this terminal will send"),
        ))
    }
}

pub fn fetch_diagnostics(client: &DaemonClient) -> Result<Value, Problem> {
    client.get("/v1/computer/diagnostics", QUERY_TIMEOUT)
}

pub fn check_again(client: &DaemonClient) -> Result<Value, Problem> {
    client.post("/v1/computer/diagnostics/refresh", None, QUERY_TIMEOUT)
}

pub fn fetch_sessions(client: &DaemonClient) -> Result<Value, Problem> {
    client.get("/v1/computer/sessions", QUERY_TIMEOUT)
}

pub fn stop_browser(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/computer/sessions/", "/stop")?;
    client.post(&path, None, WRITE_TIMEOUT)
}

pub fn fetch_access(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/agents/", "/computer")?;
    client.get(&path, QUERY_TIMEOUT)
}

pub fn set_browser(
    client: &DaemonClient,
    bot_id: &str,
    on: bool,
    key: &str,
) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/agents/", "/computer")?;
    client.put_keyed(&path, Some(&json!({ "browser": on })), WRITE_TIMEOUT, key)
}

#[cfg(test)]
mod tests {
    use super::agent_path;

    #[test]
    fn only_plain_agent_ids_become_paths() {
        assert_eq!(
            agent_path("research", "/v1/agents/", "/computer")
                .as_deref()
                .ok(),
            Some("/v1/agents/research/computer")
        );
        for bad in ["", "../x", "a/b", "a b", "-x", "a?b"] {
            assert!(
                agent_path(bad, "/v1/agents/", "/computer").is_err(),
                "{bad}"
            );
        }
    }
}
