//! Structured agent tools for Creator Studio planning, validation, approval,
//! dispatch, export bundles and workflow presets.

mod catalog;

use crate::json::Json;
use crate::studio::util::{RouteError, as_object, bad_request, remove};
use crate::studio::{StudioService, accounts};

pub fn list() -> Json {
    catalog::list()
}

pub fn call(service: &StudioService, name: &str, args: &Json) -> Result<Json, RouteError> {
    as_object(args, "tool arguments")?;
    if let Some(result) = plan_call(service, name, args) {
        return result;
    }
    if let Some(result) = item_call(service, name, args) {
        return result;
    }
    if let Some(result) = workflow_call(service, name, args) {
        return result;
    }
    if let Some(result) = account_call(service, name, args) {
        return result;
    }
    if let Some(result) = videogen_call(service, name, args) {
        return result;
    }
    Err((
        404,
        "tool_not_found".to_string(),
        format!("unknown studio tool {name}"),
    ))
}

fn plan_call(service: &StudioService, name: &str, args: &Json) -> Option<Result<Json, RouteError>> {
    Some(match name {
        "studio_status" => Ok(service.status()),
        "studio_platforms" => Ok(service.platform_list()),
        "studio_plan_create" => service.create_plan(args),
        "studio_plan_list" => service.list_plans(),
        "studio_plan_get" => string_arg(args, "plan_id").and_then(|id| service.get_plan(&id)),
        "studio_plan_update" => string_arg(args, "plan_id")
            .and_then(|id| service.update_plan(&id, &without(args, &["plan_id"]))),
        "studio_plan_delete" => string_arg(args, "plan_id").and_then(|id| service.delete_plan(&id)),
        _ => return None,
    })
}

fn item_call(service: &StudioService, name: &str, args: &Json) -> Option<Result<Json, RouteError>> {
    let result = match name {
        "studio_item_add" => string_arg(args, "plan_id")
            .and_then(|id| service.add_item(&id, &without(args, &["plan_id"]))),
        "studio_item_get" => pair_args(args).and_then(|(p, i)| service.get_item(&p, &i)),
        "studio_item_update" => pair_args(args).and_then(|(p, i)| {
            service.update_item(&p, &i, &without(args, &["plan_id", "item_id"]))
        }),
        "studio_item_validate" => pair_args(args).and_then(|(p, i)| service.validate_item(&p, &i)),
        "studio_item_draft" => pair_args(args).and_then(|(p, i)| service.mark_draft(&p, &i)),
        "studio_item_submit" => pair_args(args).and_then(|(p, i)| service.submit_item(&p, &i)),
        "studio_item_schedule" => pair_args(args).and_then(|(p, i)| {
            service.schedule_item(&p, &i, &without(args, &["plan_id", "item_id"]))
        }),
        "studio_item_approve" => pair_args(args).and_then(|(p, i)| {
            service.approve_item(&p, &i, &without(args, &["plan_id", "item_id"]))
        }),
        "studio_item_reschedule" => pair_args(args).and_then(|(p, i)| {
            service.reschedule_item(&p, &i, &without(args, &["plan_id", "item_id"]))
        }),
        "studio_item_publish" => pair_args(args).and_then(|(p, i)| {
            service.publish_item(&p, &i, &without(args, &["plan_id", "item_id"]))
        }),
        "studio_variants_derive" => string_arg(args, "plan_id")
            .and_then(|id| service.derive_variants(&id, &without(args, &["plan_id"]))),
        "studio_export_bundle" => pair_args(args).and_then(|(p, i)| service.export_item(&p, &i)),
        _ => return None,
    };
    Some(result)
}

fn workflow_call(
    service: &StudioService,
    name: &str,
    args: &Json,
) -> Option<Result<Json, RouteError>> {
    Some(match name {
        "studio_workflow_list" => Ok(service.list_workflows()),
        "studio_workflow_run" => service.run_workflow(args),
        _ => return None,
    })
}

fn account_call(
    service: &StudioService,
    name: &str,
    args: &Json,
) -> Option<Result<Json, RouteError>> {
    Some(match name {
        "studio_account_list" => accounts::list_accounts(service).map(Json::Array),
        "studio_account_connect" => accounts::upsert_account(service, args),
        "studio_account_remove" => {
            string_arg(args, "account_id").and_then(|id| accounts::delete_account(service, &id))
        }
        "studio_account_refresh" => string_arg(args, "account_id").and_then(|id| {
            accounts::now_epoch().and_then(|epoch| accounts::refresh_account(service, &id, epoch))
        }),
        _ => return None,
    })
}

fn videogen_call(
    service: &StudioService,
    name: &str,
    args: &Json,
) -> Option<Result<Json, RouteError>> {
    Some(match name {
        "studio_videogen_adapters" => Ok(service.videogen_list_adapters()),
        "studio_videogen_estimate" => service.videogen_estimate(args),
        "studio_videogen_draft" => service.videogen_submit_draft(args),
        "studio_videogen_promote" => string_arg(args, "job_id")
            .and_then(|id| service.videogen_promote_job(&id, &without(args, &["job_id"]))),
        "studio_videogen_status" => {
            string_arg(args, "job_id").and_then(|id| service.videogen_get_job(&id))
        }
        "studio_videogen_cancel" => {
            string_arg(args, "job_id").and_then(|id| service.videogen_cancel_job(&id))
        }
        _ => return None,
    })
}

fn string_arg(args: &Json, key: &str) -> Result<String, RouteError> {
    args.get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| bad_request("invalid_field", format!("{key} is required")))
}

fn pair_args(args: &Json) -> Result<(String, String), RouteError> {
    Ok((string_arg(args, "plan_id")?, string_arg(args, "item_id")?))
}

fn without(args: &Json, keys: &[&str]) -> Json {
    let mut object = args.clone();
    for key in keys {
        remove(&mut object, key);
    }
    object
}
