use crate::json::Json;
use crate::store::Store;
use crate::supervisor::coding::CodingError;

pub const SOURCE: &str = "hutch:coding";

pub fn append_binding(store: &Store, run_id: &str, binding: &Json) -> Result<Json, CodingError> {
    store
        .append_unmapped(run_id, SOURCE, "coding run binding", binding.clone())
        .map_err(store_error)
}

pub fn append_artifact(store: &Store, run_id: &str, artifact: &Json) -> Result<Json, CodingError> {
    let artifact_id = artifact
        .get("artifact_id")
        .and_then(Json::as_str)
        .unwrap_or("diff");
    store
        .append_unmapped(
            run_id,
            SOURCE,
            &format!("coding diff artifact: {artifact_id}"),
            artifact.clone(),
        )
        .map_err(store_error)
}

pub fn append_resolution(
    store: &Store,
    run_id: &str,
    artifact_id: &str,
    resolution: &Json,
) -> Result<Json, CodingError> {
    store
        .append_unmapped(
            run_id,
            SOURCE,
            &format!("coding diff resolution: {artifact_id}"),
            resolution.clone(),
        )
        .map_err(store_error)
}

pub fn append_discard(
    store: &Store,
    run_id: &str,
    artifact_id: &str,
    raw: &Json,
) -> Result<Json, CodingError> {
    store
        .append_unmapped(
            run_id,
            SOURCE,
            &format!("coding diff discarded: {artifact_id}"),
            raw.clone(),
        )
        .map_err(store_error)
}

pub fn append_checks(store: &Store, run_id: &str, raw: &Json) -> Result<Json, CodingError> {
    store
        .append_unmapped(run_id, SOURCE, "coding checks and self-review", raw.clone())
        .map_err(store_error)
}

pub fn latest_artifact(store: &Store, run_id: &str) -> Result<Option<Json>, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    let mut artifact = None;
    for record in &records {
        if record.get("run_id").and_then(Json::as_str) != Some(run_id) {
            continue;
        }
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some(SOURCE)
        {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        if raw.get("artifact_kind").and_then(Json::as_str) == Some("coding_diff") {
            artifact = Some(raw.clone());
            continue;
        }
        if raw.get("artifact_kind").and_then(Json::as_str) == Some("coding_diff_discarded")
            && let Some(current) = artifact.as_mut()
            && current.get("artifact_id") == raw.get("artifact_id")
        {
            set_field(current, "state", Json::string("discarded"));
            set_field(current, "discard", raw.clone());
            continue;
        }
        if raw.get("artifact_kind").and_then(Json::as_str) == Some("coding_diff_resolution")
            && let Some(current) = artifact.as_mut()
            && current.get("artifact_id") == raw.get("artifact_id")
        {
            if let Some(state) = raw.get("state") {
                set_field(current, "state", state.clone());
            }
            if let Some(files) = raw.get("files") {
                set_field(current, "files", files.clone());
            }
            set_field(current, "resolution", raw.clone());
        }
    }
    Ok(artifact)
}

pub fn projection(store: &Store, run_id: &str) -> Result<Option<Json>, String> {
    latest_artifact(store, run_id)
}

fn set_field(target: &mut Json, key: &str, value: Json) {
    if let Json::Object(entries) = target {
        if let Some(existing) = entries.iter_mut().find(|(name, _)| name == key) {
            existing.1 = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
}

fn store_error(error: crate::store::StoreError) -> CodingError {
    CodingError::new("backend_error", format!("transcript store: {error}"))
}
