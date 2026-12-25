//! Persistence and hash-bound approval verification for typed `EditPlan`
//! artifacts under `<app-data>/studio/edit-plans/<edit_plan_id>.json`.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::media::util::{bad_request, error, set};
use crate::media::{RouteError, validate};
use crate::sha256::sha256_hex;
use crate::supervisor::paths::write_atomic;

pub const SCHEMA_VERSION: &str = crate::versions::STUDIO_PLAN_SCHEMA_VERSION;

pub fn edit_plans_dir(app_data: &Path) -> PathBuf {
    app_data.join("studio").join("edit-plans")
}

pub fn edit_plan_path(app_data: &Path, edit_plan_id: &str) -> PathBuf {
    edit_plans_dir(app_data).join(format!("{edit_plan_id}.json"))
}

pub fn compute_plan_hash(plan: &Json) -> String {
    let canonical = Json::object(vec![
        ("project_id", get_or_null(plan, "project_id")),
        ("style_profile_id", get_or_null(plan, "style_profile_id")),
        ("selected_takes", get_or_null(plan, "selected_takes")),
        ("cut_list", get_or_null(plan, "cut_list")),
        ("angle_switches", get_or_null(plan, "angle_switches")),
        (
            "zooms_and_punch_ins",
            get_or_null(plan, "zooms_and_punch_ins"),
        ),
        ("b_roll_slots", get_or_null(plan, "b_roll_slots")),
        (
            "emphasized_caption_words",
            get_or_null(plan, "emphasized_caption_words"),
        ),
        ("chapter_markers", get_or_null(plan, "chapter_markers")),
        ("proposed_shorts", get_or_null(plan, "proposed_shorts")),
    ]);
    format!("sha256:{}", sha256_hex(canonical.to_string().as_bytes()))
}

fn get_or_null(obj: &Json, key: &str) -> Json {
    obj.get(key).cloned().unwrap_or(Json::Null)
}

pub fn approval_bound(plan: &Json) -> bool {
    let current = compute_plan_hash(plan);
    let stored_ok = plan
        .get("plan_hash")
        .and_then(Json::as_str)
        .is_some_and(|h| h == current);
    let approval = plan.get("approval");
    let approved = approval.and_then(|a| a.get("state")).and_then(Json::as_str) == Some("approved");
    let bound = approval
        .and_then(|a| a.get("bound_hash"))
        .and_then(Json::as_str)
        .is_some_and(|h| h == current);
    let hard_no_ok = plan
        .get("hard_no_audit")
        .and_then(|a| a.get("passed"))
        .and_then(Json::as_bool)
        .unwrap_or(true);
    stored_ok && approved && bound && hard_no_ok
}

pub fn save_plan(app_data: &Path, plan: &Json) -> Result<(), RouteError> {
    let id = plan
        .get("edit_plan_id")
        .and_then(Json::as_str)
        .unwrap_or("");
    if !validate::valid_id(id) {
        return Err(bad_request(
            "invalid_edit_plan_id",
            "edit_plan_id malformed",
        ));
    }
    write_atomic(&edit_plan_path(app_data, id), &format!("{plan}\n")).map_err(|err| {
        error(
            500,
            "edit_plan_write_failed",
            format!("cannot write edit plan: {err}"),
        )
    })
}

pub fn load_plan(app_data: &Path, edit_plan_id: &str) -> Result<Json, RouteError> {
    if !validate::valid_id(edit_plan_id) {
        return Err(bad_request(
            "invalid_edit_plan_id",
            "edit_plan_id malformed",
        ));
    }
    let path = edit_plan_path(app_data, edit_plan_id);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        error(
            404,
            "edit_plan_not_found",
            format!("edit plan {edit_plan_id} does not exist"),
        )
    })?;
    json::parse(&text)
        .map_err(|err| error(500, "edit_plan_corrupt", format!("{edit_plan_id}: {err}")))
}

pub fn list_plans(app_data: &Path, project_id: Option<&str>) -> Result<Vec<Json>, RouteError> {
    let root = edit_plans_dir(app_data);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(error(
                500,
                "edit_plan_unreadable",
                format!("cannot read edit plans: {err}"),
            ));
        }
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        let Ok(plan) = load_plan(app_data, id) else {
            continue;
        };
        if let Some(pid) = project_id
            && plan.get("project_id").and_then(Json::as_str) != Some(pid)
        {
            continue;
        }
        out.push(plan);
    }
    out.sort_by(|a, b| {
        a.get("edit_plan_id")
            .and_then(Json::as_str)
            .cmp(&b.get("edit_plan_id").and_then(Json::as_str))
    });
    Ok(out)
}

pub fn pending_approval() -> Json {
    Json::object(vec![
        ("state", Json::string("pending")),
        ("bound_hash", Json::Null),
        ("decided_by", Json::Null),
        ("decided_at", Json::Null),
    ])
}

pub fn stamp_hash(plan: &mut Json) -> String {
    let hash = compute_plan_hash(plan);
    set(plan, "plan_hash", Json::string(&hash));
    hash
}
