//! Typed agent tool catalog and execution dispatch.

mod catalog;
mod catalog_assistant;

use std::sync::Arc;

use crate::json::Json;
use crate::media::util::{as_object, bad_request, error, remove, set};
use crate::media::{MediaService, RouteError};

pub fn list() -> Json {
    let mut items = match catalog::list() {
        Json::Array(list) => list,
        _ => Vec::new(),
    };
    items.extend(catalog_assistant::list_assistant_tools());
    Json::Array(items)
}

pub fn call(service: &Arc<MediaService>, name: &str, args: &Json) -> Result<Json, RouteError> {
    as_object(args, "tool arguments")?;
    if let Some(result) = call_assistant(service, name, args) {
        return result;
    }
    match name {
        "media_probe" => service.probe(args),
        "media_analyze" => service.analyze(args),
        "media_project_create" => service.create_project(args),
        "media_project_get" => project_get(service, args),
        "media_timeline_apply" => timeline_apply(service, args),
        "media_timeline_undo" => timeline_undo(service, args),
        "media_render_preview" => render(service, args, "preview"),
        "media_render_final" => render(service, args, "final"),
        "media_job_status" => job_status(service, args),
        "media_job_cancel" => job_cancel(service, args),
        "media_verify" => service.verify_path(args),
        "media_thumbnail" => service.thumbnail(args),
        other => Err(error(
            404,
            "tool_not_found",
            format!("unknown media tool {other}"),
        )),
    }
}

fn project_get(service: &Arc<MediaService>, args: &Json) -> Result<Json, RouteError> {
    reject_unknown(args, &["project_id"], "media_project_get")?;
    service.project_get(&string_arg(args, "project_id")?)
}

fn timeline_apply(service: &Arc<MediaService>, args: &Json) -> Result<Json, RouteError> {
    reject_unknown(
        args,
        &["project_id", "expected_revision", "op"],
        "media_timeline_apply",
    )?;
    let project_id = string_arg(args, "project_id")?;
    let mut body = Vec::new();
    if let Some(expected) = args.get("expected_revision") {
        body.push(("expected_revision".to_string(), expected.clone()));
    }
    let op = args
        .get("op")
        .ok_or_else(|| bad_request("invalid_operation", "op is required"))?
        .clone();
    body.push(("op".to_string(), op));
    service.project_op(&project_id, &Json::Object(body))
}

fn timeline_undo(service: &Arc<MediaService>, args: &Json) -> Result<Json, RouteError> {
    reject_unknown(
        args,
        &["project_id", "expected_revision"],
        "media_timeline_undo",
    )?;
    let project_id = string_arg(args, "project_id")?;
    let mut body = Vec::new();
    if let Some(expected) = args.get("expected_revision") {
        body.push(("expected_revision".to_string(), expected.clone()));
    }
    service.project_undo(&project_id, &Json::Object(body))
}

fn render(service: &Arc<MediaService>, args: &Json, kind: &str) -> Result<Json, RouteError> {
    let name = if kind == "preview" {
        "media_render_preview"
    } else {
        "media_render_final"
    };
    reject_unknown(
        args,
        &[
            "project_id",
            "output",
            "overwrite",
            "options",
            "idempotency_key",
            "edit_plan_id",
        ],
        name,
    )?;
    let project_id = string_arg(args, "project_id")?;
    let mut body = args.clone();
    remove(&mut body, "project_id");
    set(&mut body, "kind", Json::string(kind));
    let key = args
        .get("idempotency_key")
        .and_then(Json::as_str)
        .map(str::to_string);
    service.submit_render(&project_id, &body, key)
}

fn job_status(service: &Arc<MediaService>, args: &Json) -> Result<Json, RouteError> {
    reject_unknown(args, &["job_id"], "media_job_status")?;
    service.job_snapshot(&string_arg(args, "job_id")?)
}

fn job_cancel(service: &Arc<MediaService>, args: &Json) -> Result<Json, RouteError> {
    reject_unknown(args, &["job_id"], "media_job_cancel")?;
    let (_, snapshot) = service.cancel_job(&string_arg(args, "job_id")?)?;
    Ok(snapshot)
}

use crate::media::util::reject_unknown;

fn call_assistant(
    service: &Arc<MediaService>,
    name: &str,
    args: &Json,
) -> Option<Result<Json, RouteError>> {
    Some(match name {
        "video_tool_preflight" => {
            let refresh = args.get("refresh").and_then(Json::as_bool).unwrap_or(false);
            service.video_tool_preflight(refresh)
        }
        "style_profile_get" => {
            string_arg(args, "profile_id").and_then(|id| service.style_profile_get(&id))
        }
        "style_profile_save" => service.style_profile_save(args),
        "style_profile_confirm" => {
            string_arg(args, "profile_id").and_then(|id| service.style_profile_confirm(&id))
        }
        "style_analyze" => service.style_analyze(args),
        "media_normalize_vfr" => service.normalize_vfr(args),
        "media_sync_multicam" => service.sync_multicam(args),
        "media_match_script" => service.match_script(args),
        "edit_plan_create" => service.edit_plan_create(args),
        "edit_plan_get" => {
            string_arg(args, "edit_plan_id").and_then(|id| service.edit_plan_get(&id))
        }
        "edit_plan_approve" => string_arg(args, "edit_plan_id")
            .and_then(|id| service.edit_plan_approve(&id, &without_key(args, "edit_plan_id"))),
        "edit_plan_revise" => string_arg(args, "edit_plan_id")
            .and_then(|id| service.edit_plan_revise(&id, &without_key(args, "edit_plan_id"))),
        "cut_and_render" => string_arg(args, "edit_plan_id")
            .and_then(|id| service.cut_and_render(&id, &without_key(args, "edit_plan_id"))),
        "media_nle_export" => string_arg(args, "project_id")
            .and_then(|id| service.export_nle(&id, &without_key(args, "project_id"))),
        "delivery_check" => service.delivery_check(args),
        "delivery_check_resolve" => string_arg(args, "qc_id")
            .and_then(|id| service.qc_resolve(&id, &without_key(args, "qc_id"))),
        _ => return None,
    })
}

fn without_key(args: &Json, key: &str) -> Json {
    let mut next = args.clone();
    remove(&mut next, key);
    next
}

fn string_arg(args: &Json, key: &str) -> Result<String, RouteError> {
    args.get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| bad_request("invalid_field", format!("{key} is required")))
}
