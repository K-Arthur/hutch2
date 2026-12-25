//! Workflow input parsing: campaign, source asset, variants and schedule.

use crate::json::Json;
use crate::studio::model;
use crate::studio::util::{
    RouteError, bad_request, optional_string, optional_u64, parse_utc, reject_unknown,
};

use super::{TEMPLATE_STAGES, templates_json};

fn first_asset_id(plan: &Json) -> Option<String> {
    plan.get("source_assets")
        .and_then(Json::as_array)
        .and_then(|assets| assets.first())
        .and_then(|asset| asset.get("asset_id"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub(super) fn derive_input(body: &Json, plan: &Json, variants: &[Json]) -> Json {
    let base_copy = body
        .get("base_copy")
        .cloned()
        .unwrap_or(Json::object(vec![]));
    let source_asset_id = first_asset_id(plan);
    Json::object(vec![
        ("base_copy", base_copy),
        ("variants", Json::Array(variants.to_vec())),
        (
            "source_asset_id",
            source_asset_id.map(Json::string).unwrap_or(Json::Null),
        ),
    ])
}

pub(super) fn workflow_metadata(template_id: &str, template: &Json, now: &str) -> Json {
    let stages = TEMPLATE_STAGES
        .iter()
        .map(|stage| {
            Json::object(vec![
                ("name", Json::string(*stage)),
                ("status", Json::string("pending")),
            ])
        })
        .collect();
    Json::object(vec![
        ("template", Json::string(template_id)),
        ("name", template.get("name").cloned().unwrap_or(Json::Null)),
        ("stages", Json::Array(stages)),
        ("ran_at", Json::string(now)),
    ])
}

pub(super) fn find_template(id: &str) -> Result<Json, RouteError> {
    let list = templates_json();
    list.as_array()
        .into_iter()
        .flatten()
        .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
        .cloned()
        .ok_or_else(|| {
            bad_request(
                "unknown_template",
                format!("workflow template {id} is not built in"),
            )
        })
}

pub(super) fn plan_input(body: &Json, template: &Json) -> Result<Json, RouteError> {
    let campaign = match body.get("campaign") {
        Some(campaign) => campaign.clone(),
        None => {
            let name = template
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("Creator plan");
            Json::object(vec![("name", Json::string(name))])
        }
    };
    let mut fields = vec![("campaign", campaign)];
    for key in ["schedule_policy", "auto_publish"] {
        if let Some(value) = body.get(key) {
            fields.push((key, value.clone()));
        }
    }
    let assets = source_assets(body)?;
    if !assets.is_empty() {
        fields.push(("source_assets", Json::Array(assets)));
    }
    Ok(Json::object(fields))
}

pub(super) fn source_assets(body: &Json) -> Result<Vec<Json>, RouteError> {
    if let Some(list) = body.get("source_assets") {
        let items = list
            .as_array()
            .ok_or_else(|| bad_request("invalid_request", "source_assets must be an array"))?;
        return items.iter().map(model::normalize_source_asset).collect();
    }
    match body.get("source_asset") {
        Some(asset) if !matches!(asset, Json::Null) => {
            if asset.as_object().is_none() {
                return Err(bad_request(
                    "invalid_request",
                    "source_asset must be an object",
                ));
            }
            Ok(vec![model::normalize_source_asset(asset)?])
        }
        _ => Ok(Vec::new()),
    }
}

pub(super) fn variants_input(body: &Json, template: &Json) -> Result<Vec<Json>, RouteError> {
    if let Some(variants) = body.get("variants") {
        let items = variants
            .as_array()
            .ok_or_else(|| bad_request("invalid_request", "variants must be an array"))?;
        if items.is_empty() || items.len() > 32 {
            return Err(bad_request(
                "invalid_request",
                "variants must have 1-32 entries",
            ));
        }
        return Ok(items.to_vec());
    }
    let platforms = match body.get("platforms") {
        Some(value) => value
            .as_array()
            .ok_or_else(|| bad_request("invalid_request", "platforms must be an array"))?
            .to_vec(),
        None => template
            .get("default_platforms")
            .and_then(Json::as_array)
            .map(|items| items.to_vec())
            .unwrap_or_default(),
    };
    Ok(platforms
        .into_iter()
        .filter_map(|value| {
            value
                .as_str()
                .map(|text| Json::object(vec![("platform", Json::string(text))]))
        })
        .collect())
}

pub(super) fn schedule_input(body: &Json) -> Result<Option<(String, u64, String)>, RouteError> {
    let Some(value) = body.get("schedule") else {
        return Ok(None);
    };
    reject_unknown(
        value,
        &["start", "interval_seconds", "timezone"],
        "schedule",
    )?;
    let start = optional_string(value, "start", "schedule")?
        .ok_or_else(|| bad_request("invalid_schedule", "schedule.start is required"))?;
    parse_utc(&start).map_err(|_| {
        bad_request(
            "invalid_schedule",
            "schedule.start must be RFC3339 UTC with Z",
        )
    })?;
    let interval = optional_u64(value, "interval_seconds", "schedule")?.unwrap_or(60);
    if interval == 0 || interval > 86_400 {
        return Err(bad_request(
            "invalid_schedule",
            "interval_seconds must be 1..=86400",
        ));
    }
    let timezone =
        optional_string(value, "timezone", "schedule")?.unwrap_or_else(|| "UTC".to_string());
    if !model::valid_timezone(&timezone) {
        return Err(bad_request(
            "invalid_schedule",
            "timezone name is malformed",
        ));
    }
    Ok(Some((start, interval, timezone)))
}
