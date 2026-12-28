//! `/v1/routines` calls the Routines screen makes. Every change carries an
//! Idempotency-Key, so a retried keypress replays instead of acting twice.

use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;
use crate::work::routines::RoutineFile;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Routine ids are bot-style ids; anything else never reaches a URL path.
fn checked_path(id: &str, suffix: &str) -> Result<String, Problem> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_');
    if valid {
        Ok(format!("/v1/routines/{id}{suffix}"))
    } else {
        Err(Problem::new(
            0,
            "invalid_routine_id",
            format!("{id:?} is not a routine id this terminal will send"),
        ))
    }
}

pub fn fetch_routine_files(client: &DaemonClient) -> Result<Vec<RoutineFile>, Problem> {
    let value = client.get("/v1/routines", QUERY_TIMEOUT)?;
    serde_json::from_value(value)
        .map_err(|error| Problem::new(0, "invalid_payload", error.to_string()))
}

pub fn set_routine_enabled(
    client: &DaemonClient,
    id: &str,
    enabled: bool,
    key: &str,
) -> Result<Value, Problem> {
    let path = checked_path(id, "")?;
    client.patch_keyed(
        &path,
        Some(&json!({ "enabled": enabled })),
        WRITE_TIMEOUT,
        key,
    )
}

pub fn run_routine_now(client: &DaemonClient, id: &str, key: &str) -> Result<Value, Problem> {
    let path = checked_path(id, "/run")?;
    client.post_keyed(&path, None, WRITE_TIMEOUT, key)
}

pub fn fetch_routine_history(client: &DaemonClient, id: &str) -> Result<Value, Problem> {
    let path = checked_path(id, "/runs")?;
    client.get(&path, QUERY_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::checked_path;

    #[test]
    fn only_plain_ids_become_paths() {
        assert_eq!(
            checked_path("weekly-report", "/run").expect("path"),
            "/v1/routines/weekly-report/run"
        );
        for bad in ["", "../hooks", "a/b", "A", "x?y", "assistant:alpha"] {
            assert!(checked_path(bad, "").is_err(), "{bad}");
        }
    }
}
