//! Local-first storage for Creator Studio under `<app-data>/studio/`:
//! plans, account references (never tokens), the publish idempotency ledger
//! and export bundles. All writes are atomic.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::store::Store;
use crate::studio::model;
use crate::studio::util::{RouteError, error, not_found, valid_id};

use crate::supervisor::paths::write_atomic;

pub const ACCOUNTS_SCHEMA: &str = crate::versions::STUDIO_PLAN_SCHEMA_VERSION;

pub fn studio_root(app_data: &Path) -> PathBuf {
    app_data.join("studio")
}

pub fn plans_dir(app_data: &Path) -> PathBuf {
    studio_root(app_data).join("plans")
}

pub fn plan_path(app_data: &Path, plan_id: &str) -> PathBuf {
    plans_dir(app_data).join(format!("{plan_id}.json"))
}

pub fn accounts_path(app_data: &Path) -> PathBuf {
    studio_root(app_data).join("accounts.json")
}

pub fn ledger_path(app_data: &Path) -> PathBuf {
    studio_root(app_data).join("publish-ledger.json")
}

pub fn exports_dir(app_data: &Path) -> PathBuf {
    studio_root(app_data).join("exports")
}

pub fn load_plan(app_data: &Path, plan_id: &str) -> Result<Json, RouteError> {
    if !valid_id(plan_id) {
        return Err((
            400,
            "invalid_plan_id".to_string(),
            "plan id is malformed".to_string(),
        ));
    }
    let path = plan_path(app_data, plan_id);
    let text = std::fs::read_to_string(&path)
        .map_err(|_| not_found("plan_not_found", format!("plan {plan_id} does not exist")))?;
    let doc = json::parse(&text)
        .map_err(|err| error(500, "plan_corrupt", format!("plan {plan_id}: {err}")))?;
    model::validate_plan_shape(&doc, plan_id)
        .map_err(|(_, code, message)| (500, code, format!("plan {plan_id}: {message}")))?;
    Ok(doc)
}

pub fn save_plan(app_data: &Path, doc: &Json) -> Result<(), RouteError> {
    let plan_id = doc.get("plan_id").and_then(Json::as_str).unwrap_or("");
    if !valid_id(plan_id) {
        return Err(error(400, "invalid_plan_id", "plan id is malformed"));
    }
    model::validate_plan_shape(doc, plan_id)?;
    let path = plan_path(app_data, plan_id);
    write_atomic(&path, &format!("{doc}\n")).map_err(|err| {
        error(
            500,
            "plan_write_failed",
            format!("cannot write plan: {err}"),
        )
    })
}

pub fn list_plan_summaries(app_data: &Path) -> Result<Vec<Json>, RouteError> {
    let root = plans_dir(app_data);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(error(
                500,
                "plans_unreadable",
                format!("cannot read plans: {err}"),
            ));
        }
    };
    let mut summaries = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(plan_id) = name.strip_suffix(".json") else {
            continue;
        };
        let Ok(doc) = load_plan(app_data, plan_id) else {
            continue;
        };
        summaries.push(summary_of(&doc));
    }
    summaries.sort_by(|left, right| {
        left.get("plan_id")
            .and_then(Json::as_str)
            .cmp(&right.get("plan_id").and_then(Json::as_str))
    });
    Ok(summaries)
}

fn summary_of(doc: &Json) -> Json {
    let items = doc
        .get("items")
        .and_then(Json::as_array)
        .map(<[Json]>::len)
        .unwrap_or(0);
    let mut counts: Vec<(String, Json)> = Vec::new();
    for item in doc
        .get("items")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let state = item
            .get("state")
            .and_then(Json::as_str)
            .unwrap_or("unknown");
        let entry = counts.iter_mut().find(|(key, _)| key == state);
        match entry {
            Some((_, value)) => {
                let next = value.as_u64().unwrap_or(0) + 1;
                *value = Json::from(next);
            }
            None => counts.push((state.to_string(), Json::from(1u64))),
        }
    }
    Json::object(vec![
        ("plan_id", doc.get("plan_id").cloned().unwrap_or(Json::Null)),
        (
            "campaign",
            doc.get("campaign").cloned().unwrap_or(Json::Null),
        ),
        ("item_count", Json::from(items)),
        ("items_by_state", Json::Object(counts)),
        (
            "schedule_policy",
            doc.get("schedule_policy").cloned().unwrap_or(Json::Null),
        ),
        (
            "updated_at",
            doc.get("updated_at").cloned().unwrap_or(Json::Null),
        ),
    ])
}

pub fn delete_plan(app_data: &Path, plan_id: &str) -> Result<Json, RouteError> {
    if !valid_id(plan_id) {
        return Err(error(400, "invalid_plan_id", "plan id is malformed"));
    }
    let path = plan_path(app_data, plan_id);
    if !path.exists() {
        return Err(not_found(
            "plan_not_found",
            format!("plan {plan_id} does not exist"),
        ));
    }
    std::fs::remove_file(&path).map_err(|err| {
        error(
            500,
            "plan_delete_failed",
            format!("cannot delete plan: {err}"),
        )
    })?;
    Ok(Json::object(vec![
        ("deleted", Json::from(true)),
        ("plan_id", Json::string(plan_id)),
    ]))
}

pub fn load_accounts(app_data: &Path) -> Result<Vec<Json>, RouteError> {
    let path = accounts_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(error(
                500,
                "accounts_unreadable",
                format!("cannot read accounts: {err}"),
            ));
        }
    };
    let doc = json::parse(&text)
        .map_err(|err| error(500, "accounts_corrupt", format!("accounts file: {err}")))?;
    let accounts = doc
        .get("accounts")
        .and_then(Json::as_array)
        .ok_or_else(|| error(500, "accounts_corrupt", "accounts must be an array"))?;
    Ok(accounts.to_vec())
}

pub fn save_accounts(app_data: &Path, accounts: &[Json]) -> Result<(), RouteError> {
    let doc = Json::object(vec![
        ("schema_version", Json::string(ACCOUNTS_SCHEMA)),
        ("accounts", Json::Array(accounts.to_vec())),
    ]);
    write_atomic(&accounts_path(app_data), &format!("{doc}\n")).map_err(|err| {
        error(
            500,
            "accounts_write_failed",
            format!("cannot write accounts: {err}"),
        )
    })
}

pub fn load_ledger(app_data: &Path) -> Result<Json, RouteError> {
    let path = ledger_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Json::object(vec![]));
        }
        Err(err) => {
            return Err(error(
                500,
                "ledger_unreadable",
                format!("cannot read ledger: {err}"),
            ));
        }
    };
    json::parse(&text).map_err(|err| error(500, "ledger_corrupt", format!("ledger file: {err}")))
}

pub fn save_ledger(app_data: &Path, ledger: &Json) -> Result<(), RouteError> {
    write_atomic(&ledger_path(app_data), &format!("{ledger}\n")).map_err(|err| {
        error(
            500,
            "ledger_write_failed",
            format!("cannot write ledger: {err}"),
        )
    })
}

pub fn record_event(
    store: &Store,
    plan_id: &str,
    item_id: &str,
    action: &str,
    raw: Json,
) -> Result<(), String> {
    let mut record = raw;
    if record.as_object().is_some() {
        crate::studio::util::set(&mut record, "plan_id", Json::string(plan_id));
        crate::studio::util::set(&mut record, "item_id", Json::string(item_id));
    }
    store
        .append_session_unmapped(
            "studio",
            "hutch:studio",
            &format!("studio {action}"),
            record,
        )
        .map(|_| ())
        .map_err(|err| err.to_string())
}
