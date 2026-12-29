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

pub fn takeover(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/computer/sessions/", "/takeover")?;
    client.post(&path, None, WRITE_TIMEOUT)
}

pub fn handback(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/computer/sessions/", "/handback")?;
    client.post(&path, None, WRITE_TIMEOUT)
}

pub fn pause(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/computer/sessions/", "/pause")?;
    client.post(&path, None, WRITE_TIMEOUT)
}

pub fn resume(client: &DaemonClient, bot_id: &str) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/computer/sessions/", "/resume")?;
    client.post(&path, None, WRITE_TIMEOUT)
}

/// The run's browser rows for terminal screen 65. Run ids are minted by the
/// daemon; anything else never reaches a URL path.
pub fn fetch_run_screen(client: &DaemonClient, run_id: &str) -> Result<Value, Problem> {
    let valid = !run_id.is_empty()
        && run_id.len() <= 64
        && run_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if !valid {
        return Err(Problem::new(
            0,
            "invalid_run_id",
            format!("{run_id:?} is not a run id this terminal will send"),
        ));
    }
    client.get(&format!("/v1/runs/{run_id}/screen"), QUERY_TIMEOUT)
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

/// Downloads a computer approval's redacted PNG to a private temp file and
/// opens it in the system viewer. The terminal itself never draws it.
pub fn open_approval_picture(client: &DaemonClient, approval_id: &str) -> Result<String, Problem> {
    let valid = !approval_id.is_empty()
        && approval_id.len() <= 128
        && approval_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if !valid {
        return Err(Problem::new(
            400,
            "invalid_approval_id",
            "malformed approval id",
        ));
    }
    let path = client.get_bytes(
        &format!("/v1/approvals/{approval_id}/screenshot"),
        QUERY_TIMEOUT,
    );
    let (content_type, bytes) = path?;
    if !content_type.to_ascii_lowercase().starts_with("image/png")
        || bytes.is_empty()
        || bytes.len() > 8 * 1024 * 1024
    {
        return Err(Problem::new(
            502,
            "invalid_picture",
            "the daemon did not return a PNG picture",
        ));
    }
    let dir = std::env::temp_dir().join("hutch-tui-pictures");
    std::fs::create_dir_all(&dir)
        .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
    private_mode(&dir, 0o700)?;
    let file = crate::ui::approval::computer::picture_path(&dir, approval_id)
        .ok_or_else(|| Problem::new(400, "invalid_approval_id", "malformed approval id"))?;
    std::fs::write(&file, &bytes)
        .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
    private_mode(&file, 0o600)?;
    crate::ui::approval::computer::open_in_viewer(&file)
        .map_err(|message| Problem::new(0, "viewer_unavailable", message))?;
    Ok(file.display().to_string())
}

#[cfg(unix)]
fn private_mode(path: &std::path::Path, mode: u32) -> Result<(), Problem> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|error| Problem::new(0, "io_error", error.to_string()))
}

#[cfg(not(unix))]
fn private_mode(_path: &std::path::Path, _mode: u32) -> Result<(), Problem> {
    Ok(())
}

pub fn add_site(
    client: &DaemonClient,
    bot_id: &str,
    value: &str,
    include_subdomains: bool,
    key: &str,
) -> Result<Value, Problem> {
    let path = agent_path(bot_id, "/v1/agents/", "/computer/sites")?;
    client.post_keyed(
        &path,
        Some(&json!({ "value": value, "include_subdomains": include_subdomains })),
        WRITE_TIMEOUT,
        key,
    )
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
