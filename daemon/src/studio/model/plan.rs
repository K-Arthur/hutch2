//! Plan create normalization: campaign, schedule policy, optional explicit
//! auto-publish rule and source assets.

use crate::json::Json;
use crate::studio::platform::Platform;
use crate::studio::util::{
    RouteError, bad_request, next_id, optional_bool, optional_string, optional_u64, reject_unknown,
    safe_relative_path, string_field, valid_id, valid_sha256_hex,
};

use super::SCHEMA_VERSION;

const ASSET_KEYS: &[&str] = &[
    "asset_id",
    "kind",
    "path",
    "sha256",
    "duration_us",
    "width",
    "height",
    "file_size_bytes",
    "title",
];

pub fn new_plan(body: &Json, now: &str) -> Result<Json, RouteError> {
    reject_unknown(
        body,
        &[
            "campaign",
            "schedule_policy",
            "auto_publish",
            "source_assets",
        ],
        "plan create",
    )?;
    let campaign = new_campaign(body.get("campaign"))?;
    let policy = new_schedule_policy(body.get("schedule_policy"))?;
    let auto_publish = new_auto_publish(body.get("auto_publish"))?;
    let assets = new_source_assets(body.get("source_assets"))?;
    let plan_id = next_id("plan");
    Ok(Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("plan_id", Json::string(&plan_id)),
        ("campaign", campaign),
        ("schedule_policy", policy),
        ("auto_publish", auto_publish),
        ("source_assets", Json::Array(assets)),
        ("items", Json::Array(Vec::new())),
        ("created_at", Json::string(now)),
        ("updated_at", Json::string(now)),
    ]))
}

pub fn new_campaign(value: Option<&Json>) -> Result<Json, RouteError> {
    let campaign = value.ok_or_else(|| bad_request("invalid_plan", "campaign is required"))?;
    reject_unknown(campaign, &["name", "brand_kit_id", "brief"], "campaign")?;
    let name = string_field(campaign, "name", "campaign")?;
    if name.trim().is_empty() || name.chars().count() > 120 {
        return Err(bad_request(
            "invalid_plan",
            "campaign.name must be 1-120 characters",
        ));
    }
    let brand_kit_id = optional_string(campaign, "brand_kit_id", "campaign")?
        .unwrap_or_else(|| "bk_default".to_string());
    if !valid_id(&brand_kit_id) {
        return Err(bad_request(
            "invalid_plan",
            "campaign.brand_kit_id is malformed",
        ));
    }
    let brief = optional_string(campaign, "brief", "campaign")?.unwrap_or_default();
    if brief.chars().count() > 4000 {
        return Err(bad_request("invalid_plan", "campaign.brief is too long"));
    }
    Ok(Json::object(vec![
        ("name", Json::string(name)),
        ("brand_kit_id", Json::string(brand_kit_id)),
        ("brief", Json::string(brief)),
    ]))
}

pub fn new_schedule_policy(value: Option<&Json>) -> Result<Json, RouteError> {
    let mut missed = "prompt".to_string();
    let mut grace = 900u64;
    let mut lateness = 60u64;
    if let Some(value) = value
        && !matches!(value, Json::Null)
    {
        reject_unknown(
            value,
            &["missed", "grace_seconds", "normal_lateness_seconds"],
            "schedule_policy",
        )?;
        if let Some(text) = optional_string(value, "missed", "schedule_policy")? {
            if !matches!(text.as_str(), "prompt" | "grace_window") {
                return Err(bad_request(
                    "invalid_plan",
                    "schedule_policy.missed must be prompt or grace_window",
                ));
            }
            missed = text;
        }
        if let Some(seconds) = optional_u64(value, "grace_seconds", "schedule_policy")? {
            if seconds > 86_400 {
                return Err(bad_request(
                    "invalid_plan",
                    "schedule_policy.grace_seconds must be <= 86400",
                ));
            }
            grace = seconds;
        }
        if let Some(seconds) = optional_u64(value, "normal_lateness_seconds", "schedule_policy")? {
            if seconds > 3_600 {
                return Err(bad_request(
                    "invalid_plan",
                    "schedule_policy.normal_lateness_seconds must be <= 3600",
                ));
            }
            lateness = seconds;
        }
    }
    Ok(Json::object(vec![
        ("missed", Json::string(missed)),
        ("grace_seconds", Json::from(grace)),
        ("normal_lateness_seconds", Json::from(lateness)),
    ]))
}

pub fn normalize_auto_publish(value: Option<&Json>) -> Result<Json, RouteError> {
    new_auto_publish(value)
}

fn new_auto_publish(value: Option<&Json>) -> Result<Json, RouteError> {
    let Some(value) = value.filter(|value| !matches!(value, Json::Null)) else {
        return Ok(auto_publish_json(false, Vec::new(), Vec::new(), 0));
    };
    reject_unknown(
        value,
        &["enabled", "platforms", "account_ids", "max_per_day"],
        "auto_publish",
    )?;
    let enabled = optional_bool(value, "enabled", "auto_publish")?.unwrap_or(false);
    let platforms = auto_platforms(value)?;
    let accounts = auto_accounts(value)?;
    let max_per_day = optional_u64(value, "max_per_day", "auto_publish")?.unwrap_or(0);
    if enabled && (platforms.is_empty() || max_per_day == 0) {
        return Err(bad_request(
            "invalid_plan",
            "auto_publish needs an explicit platform list and max_per_day >= 1",
        ));
    }
    Ok(auto_publish_json(enabled, platforms, accounts, max_per_day))
}

fn auto_platforms(value: &Json) -> Result<Vec<Json>, RouteError> {
    string_array(value.get("platforms"), "auto_publish.platforms")?
        .into_iter()
        .map(|name| {
            Platform::parse(&name)
                .map(|platform| Json::string(platform.as_str()))
                .ok_or_else(|| bad_request("invalid_plan", format!("unknown platform {name}")))
        })
        .collect()
}

fn auto_accounts(value: &Json) -> Result<Vec<Json>, RouteError> {
    string_array(value.get("account_ids"), "auto_publish.account_ids")?
        .into_iter()
        .map(|id| {
            if valid_id(&id) {
                Ok(Json::string(id))
            } else {
                Err(bad_request(
                    "invalid_plan",
                    "auto_publish account id is malformed",
                ))
            }
        })
        .collect()
}

fn auto_publish_json(enabled: bool, platforms: Vec<Json>, accounts: Vec<Json>, max: u64) -> Json {
    Json::object(vec![
        ("enabled", Json::from(enabled)),
        ("platforms", Json::Array(platforms)),
        ("account_ids", Json::Array(accounts)),
        ("max_per_day", Json::from(max)),
    ])
}

fn new_source_assets(value: Option<&Json>) -> Result<Vec<Json>, RouteError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| bad_request("invalid_plan", "source_assets must be an array"))?;
    let mut out = Vec::new();
    for asset in items {
        out.push(normalize_source_asset(asset)?);
    }
    Ok(out)
}

pub fn normalize_source_asset(asset: &Json) -> Result<Json, RouteError> {
    reject_unknown(asset, ASSET_KEYS, "source asset")?;
    let asset_id =
        optional_string(asset, "asset_id", "source asset")?.unwrap_or_else(|| next_id("asset"));
    if !valid_id(&asset_id) {
        return Err(bad_request("invalid_asset", "asset_id is malformed"));
    }
    let kind =
        optional_string(asset, "kind", "source asset")?.unwrap_or_else(|| "video".to_string());
    if !matches!(
        kind.as_str(),
        "video" | "audio" | "image" | "article" | "carousel"
    ) {
        return Err(bad_request(
            "invalid_asset",
            "source asset kind is not supported",
        ));
    }
    let path = optional_string(asset, "path", "source asset")?.unwrap_or_default();
    if !path.is_empty() && !safe_relative_path(&path) {
        return Err(bad_request(
            "invalid_asset",
            "source asset path must be workspace-relative",
        ));
    }
    let sha256 = optional_string(asset, "sha256", "source asset")?.unwrap_or_default();
    if !sha256.is_empty() && !valid_sha256_hex(&sha256) {
        return Err(bad_request(
            "invalid_asset",
            "source asset sha256 is malformed",
        ));
    }
    let duration_us = optional_u64(asset, "duration_us", "source asset")?.unwrap_or(0);
    let width = optional_u64(asset, "width", "source asset")?.unwrap_or(0);
    let height = optional_u64(asset, "height", "source asset")?.unwrap_or(0);
    let file_size_bytes = optional_u64(asset, "file_size_bytes", "source asset")?.unwrap_or(0);
    let title = optional_string(asset, "title", "source asset")?.unwrap_or_default();
    Ok(Json::object(vec![
        ("asset_id", Json::string(asset_id)),
        ("kind", Json::string(kind)),
        ("path", Json::string(path)),
        ("sha256", Json::string(sha256)),
        ("duration_us", Json::from(duration_us)),
        ("width", Json::from(width)),
        ("height", Json::from(height)),
        ("file_size_bytes", Json::from(file_size_bytes)),
        ("title", Json::string(title)),
    ]))
}

pub fn string_array(value: Option<&Json>, what: &str) -> Result<Vec<String>, RouteError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| bad_request("invalid_plan", format!("{what} must be an array")))?;
    items
        .iter()
        .map(|item| {
            item.as_str().map(str::to_string).ok_or_else(|| {
                bad_request("invalid_plan", format!("{what} entries must be strings"))
            })
        })
        .collect()
}
