//! Typed agent tool catalog and execution dispatch.

mod catalog;

use std::sync::Arc;

use crate::json::Json;
use crate::media::util::{as_object, bad_request, error, reject_unknown, remove, set};
use crate::media::{MediaService, RouteError};

pub fn list() -> Json {
    catalog::list()
}

pub fn call(service: &Arc<MediaService>, name: &str, args: &Json) -> Result<Json, RouteError> {
    as_object(args, "tool arguments")?;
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

fn string_arg(args: &Json, key: &str) -> Result<String, RouteError> {
    args.get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| bad_request("invalid_field", format!("{key} is required")))
}
