//! Atomic file persistence for generative video jobs and provider config.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::studio::util::{RouteError, bad_request, error, not_found, valid_id};
use crate::supervisor::paths::write_atomic;

pub const SCHEMA_VERSION: &str = crate::versions::VIDEOGEN_SCHEMA_VERSION;

pub fn videogen_dir(app_data: &Path) -> PathBuf {
    app_data.join("studio").join("videogen")
}

pub fn providers_path(app_data: &Path) -> PathBuf {
    videogen_dir(app_data).join("providers.json")
}

pub fn jobs_dir(app_data: &Path) -> PathBuf {
    videogen_dir(app_data).join("jobs")
}

pub fn job_path(app_data: &Path, job_id: &str) -> PathBuf {
    jobs_dir(app_data).join(format!("{job_id}.json"))
}

pub fn load_providers(app_data: &Path) -> Json {
    let path = providers_path(app_data);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Json::object(vec![
            ("schema_version", Json::string(SCHEMA_VERSION)),
            ("providers", Json::object(vec![])),
        ]);
    };
    json::parse(&text).unwrap_or_else(|_| {
        Json::object(vec![
            ("schema_version", Json::string(SCHEMA_VERSION)),
            ("providers", Json::object(vec![])),
        ])
    })
}

pub fn save_providers(app_data: &Path, doc: &Json) -> Result<(), RouteError> {
    write_atomic(&providers_path(app_data), &format!("{doc}\n")).map_err(|err| {
        error(
            500,
            "videogen_store_failed",
            format!("cannot save videogen providers: {err}"),
        )
    })
}

pub fn provider_config(app_data: &Path, adapter_id: &str) -> Option<Json> {
    load_providers(app_data)
        .get("providers")
        .and_then(|p| p.get(adapter_id))
        .cloned()
}

pub fn save_job(app_data: &Path, job: &Json) -> Result<(), RouteError> {
    let job_id = job.get("job_id").and_then(Json::as_str).unwrap_or("");
    if !valid_id(job_id) {
        return Err(bad_request(
            "invalid_job_id",
            "videogen job_id is malformed",
        ));
    }
    write_atomic(&job_path(app_data, job_id), &format!("{job}\n")).map_err(|err| {
        error(
            500,
            "videogen_store_failed",
            format!("cannot save videogen job: {err}"),
        )
    })
}

pub fn load_job(app_data: &Path, job_id: &str) -> Result<Json, RouteError> {
    if !valid_id(job_id) {
        return Err(bad_request(
            "invalid_job_id",
            "videogen job_id is malformed",
        ));
    }
    let text = std::fs::read_to_string(job_path(app_data, job_id)).map_err(|_| {
        not_found(
            "videogen_job_not_found",
            format!("videogen job {job_id} does not exist"),
        )
    })?;
    json::parse(&text).map_err(|err| error(500, "videogen_job_corrupt", format!("{job_id}: {err}")))
}

pub fn list_jobs(app_data: &Path) -> Result<Vec<Json>, RouteError> {
    let root = jobs_dir(app_data);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(error(
                500,
                "videogen_store_failed",
                format!("cannot read videogen jobs: {err}"),
            ));
        }
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        if let Ok(job) = load_job(app_data, id) {
            out.push(job);
        }
    }
    out.sort_by(|a, b| {
        b.get("created_at")
            .and_then(Json::as_str)
            .cmp(&a.get("created_at").and_then(Json::as_str))
    });
    Ok(out)
}
