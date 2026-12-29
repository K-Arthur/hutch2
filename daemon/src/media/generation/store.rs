//! Durable generation job records and idempotency mapping under
//! `<app-data>/media/generation/`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::{self, Json};
use crate::supervisor::paths::write_atomic;

use super::error::GenError;
use super::types::Operation;

pub const SCHEMA_VERSION: &str = crate::versions::MEDIA_GENERATION_SCHEMA_VERSION;
pub const MAX_JOBS_ON_DISK: usize = 256;
static JOB_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct JobRecord {
    pub id: String,
    pub provider: String,
    pub account_id: String,
    pub operation: Operation,
    pub model: Option<String>,
    pub state: String,
    pub progress: Option<f64>,
    pub request: Json,
    pub request_digest: String,
    pub idempotency_key: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub updated_at: String,
    pub deadline_ms: Option<i64>,
    pub remote: Option<Json>,
    pub output: Option<Json>,
    pub usage: Json,
    pub error: Option<Json>,
    pub provenance: Json,
    pub cancel_requested: bool,
}

impl JobRecord {
    pub fn new_id() -> String {
        let seq = JOB_COUNTER.fetch_add(1, Ordering::SeqCst);
        format!(
            "gen-{}-{}-{seq}",
            crate::time::unix_millis(),
            std::process::id()
        )
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.state.as_str(), "completed" | "failed" | "cancelled")
    }

    pub fn snapshot(&self) -> Json {
        Json::object(vec![
            ("job_id", Json::string(&self.id)),
            ("provider", Json::string(&self.provider)),
            ("account_id", Json::string(&self.account_id)),
            ("operation", Json::string(self.operation.as_str())),
            ("model", Json::from(self.model.clone())),
            ("state", Json::string(&self.state)),
            ("terminal", Json::from(self.is_terminal())),
            ("progress", Json::from(self.progress)),
            ("request", self.request.clone()),
            ("request_digest", Json::string(&self.request_digest)),
            ("idempotency_key", Json::from(self.idempotency_key.clone())),
            ("created_at", Json::string(&self.created_at)),
            ("started_at", Json::from(self.started_at.clone())),
            ("ended_at", Json::from(self.ended_at.clone())),
            ("updated_at", Json::string(&self.updated_at)),
            ("remote", self.remote.clone().unwrap_or(Json::Null)),
            ("output", self.output.clone().unwrap_or(Json::Null)),
            ("usage", self.usage.clone()),
            ("error", self.error.clone().unwrap_or(Json::Null)),
            ("provenance", self.provenance.clone()),
            ("cancel_requested", Json::from(self.cancel_requested)),
        ])
    }

    pub fn to_json(&self) -> Json {
        let mut value = self.snapshot();
        if let Json::Object(entries) = &mut value {
            entries.push(("schema_version".to_string(), Json::string(SCHEMA_VERSION)));
            entries.push(("deadline_ms".to_string(), Json::from(self.deadline_ms)));
        }
        value
    }

    pub fn from_json(value: &Json, context: &str) -> Result<Self, String> {
        let text = |key: &str| -> Result<String, String> {
            value
                .get(key)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("{context}: missing {key}"))
        };
        let optional_text = |key: &str| -> Option<String> {
            value.get(key).and_then(Json::as_str).map(str::to_string)
        };
        let operation_text = text("operation")?;
        let operation = Operation::parse(&operation_text)
            .ok_or_else(|| format!("{context}: unknown operation {operation_text}"))?;
        Ok(Self {
            id: text("job_id")?,
            provider: text("provider")?,
            account_id: text("account_id")?,
            operation,
            model: optional_text("model"),
            state: text("state")?,
            progress: value.get("progress").and_then(Json::as_f64),
            request: value.get("request").cloned().unwrap_or(Json::Null),
            request_digest: text("request_digest")?,
            idempotency_key: optional_text("idempotency_key"),
            created_at: text("created_at")?,
            started_at: optional_text("started_at"),
            ended_at: optional_text("ended_at"),
            updated_at: text("updated_at")?,
            deadline_ms: value.get("deadline_ms").and_then(Json::as_i64),
            remote: value
                .get("remote")
                .filter(|item| !matches!(item, Json::Null))
                .cloned(),
            output: value
                .get("output")
                .filter(|item| !matches!(item, Json::Null))
                .cloned(),
            usage: value.get("usage").cloned().unwrap_or(Json::Null),
            error: value
                .get("error")
                .filter(|item| !matches!(item, Json::Null))
                .cloned(),
            provenance: value.get("provenance").cloned().unwrap_or(Json::Null),
            cancel_requested: value
                .get("cancel_requested")
                .and_then(Json::as_bool)
                .unwrap_or(false),
        })
    }
}

pub fn generation_root(app_data: &Path) -> PathBuf {
    app_data.join("media").join("generation")
}

pub fn jobs_dir(app_data: &Path) -> PathBuf {
    generation_root(app_data).join("jobs")
}

pub fn job_path(app_data: &Path, job_id: &str) -> PathBuf {
    jobs_dir(app_data).join(format!("{job_id}.json"))
}

pub fn idempotency_path(app_data: &Path) -> PathBuf {
    generation_root(app_data).join("idempotency.json")
}

pub fn save_job(app_data: &Path, job: &JobRecord) -> Result<(), GenError> {
    let dir = jobs_dir(app_data);
    std::fs::create_dir_all(&dir).map_err(|error| {
        GenError::new(
            500,
            "generation_store_failed",
            format!("cannot create job dir: {error}"),
        )
    })?;
    write_atomic(
        &job_path(app_data, &job.id),
        &format!("{}\n", job.to_json()),
    )
    .map_err(|error| {
        GenError::new(
            500,
            "generation_store_failed",
            format!("cannot write job: {error}"),
        )
    })
}

pub fn load_jobs(app_data: &Path) -> Vec<JobRecord> {
    let Ok(entries) = std::fs::read_dir(jobs_dir(app_data)) else {
        return Vec::new();
    };
    let mut jobs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = json::parse(&text) else {
            continue;
        };
        if let Ok(job) = JobRecord::from_json(&value, &path.to_string_lossy()) {
            jobs.push(job);
        }
    }
    jobs.sort_by(|left, right| right.created_at.cmp(&left.created_at));
    jobs.truncate(MAX_JOBS_ON_DISK);
    jobs
}

/// Load the idempotency map; malformed maps fail closed to an empty map with
/// the persisted jobs still scanned by key.
pub fn load_idempotency(app_data: &Path) -> Vec<(String, String)> {
    let path = idempotency_path(app_data);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(value) = json::parse(&text) else {
        return Vec::new();
    };
    value
        .as_object()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(key, value)| value.as_str().map(|id| (key.clone(), id.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

pub fn save_idempotency(app_data: &Path, entries: &[(String, String)]) -> Result<(), GenError> {
    let dir = generation_root(app_data);
    std::fs::create_dir_all(&dir).map_err(|error| {
        GenError::new(
            500,
            "generation_store_failed",
            format!("cannot create generation dir: {error}"),
        )
    })?;
    let doc = Json::Object(
        entries
            .iter()
            .map(|(key, value)| (key.clone(), Json::string(value)))
            .collect(),
    );
    write_atomic(&idempotency_path(app_data), &format!("{doc}\n")).map_err(|error| {
        GenError::new(
            500,
            "generation_store_failed",
            format!("cannot write idempotency map: {error}"),
        )
    })
}
