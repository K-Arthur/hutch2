use crate::json::Json;

use super::super::install::InstalledRecord;
use super::{Failure, RunRecord, Status};

impl Status {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("intended", Json::string(self.intended.as_str())),
            ("daemon", Json::string(self.daemon.as_str())),
            ("pid", Json::from(self.pid)),
            ("failure", option_json(self.failure.as_ref(), failure_json)),
            (
                "active_run",
                option_json(
                    self.active_run.as_ref().filter(|run| !run.private),
                    run_json,
                ),
            ),
            (
                "runs",
                Json::Array(
                    self.runs
                        .iter()
                        .filter(|run| !run.private)
                        .map(run_json)
                        .collect(),
                ),
            ),
            ("start_to_ready_ms", Json::from(self.start_to_ready_ms)),
            (
                "last_restart_to_ready_ms",
                Json::from(self.last_restart_to_ready_ms),
            ),
            ("restart_count", Json::from(self.restart_count)),
            ("log_path", Json::string(self.log_path.to_string_lossy())),
            (
                "installed",
                option_json(self.installed.as_ref(), InstalledRecord::to_json),
            ),
            ("state_error", Json::from(self.state_error.clone())),
        ])
    }
}

fn option_json<T>(value: Option<&T>, encode: fn(&T) -> Json) -> Json {
    match value {
        Some(value) => encode(value),
        None => Json::Null,
    }
}

fn failure_json(failure: &Failure) -> Json {
    Json::object(vec![
        ("kind", Json::string(failure.kind.as_str())),
        ("message", Json::string(&failure.message)),
        (
            "log_tail",
            Json::Array(failure.log_tail.iter().map(Json::from).collect()),
        ),
        ("at", Json::string(&failure.at)),
    ])
}

fn run_json(run: &RunRecord) -> Json {
    Json::object(vec![
        ("run_id", Json::string(&run.run_id)),
        ("session_id", Json::from(run.session_id.clone())),
        ("state", Json::string(run.state.as_str())),
        ("started_at", Json::string(&run.started_at)),
        ("ended_at", Json::from(run.ended_at.clone())),
        ("detail", Json::from(run.detail.clone())),
    ])
}
