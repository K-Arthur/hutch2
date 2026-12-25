//! Multi-platform variant derivation, export bundle and desktop overview.

use crate::json::Json;
use crate::studio::platform::{Platform, violations_json};
use crate::studio::publisher::write_bundle;
use crate::studio::util::{RouteError, bad_request, not_found, optional_string, reject_unknown};
use crate::studio::{StudioService, fit, model, store};

use super::{append_item, validate_references};

impl StudioService {
    pub fn derive_variants(&self, plan_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["source_asset_id", "base_copy", "variants"],
            "derive request",
        )?;
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        let source_asset_id = optional_string(body, "source_asset_id", "derive")?;
        if let Some(asset_id) = &source_asset_id
            && model::source_asset(&plan, asset_id).is_none()
        {
            return Err(not_found(
                "asset_not_found",
                format!("source asset {asset_id} is not in the plan"),
            ));
        }
        let base_copy = body
            .get("base_copy")
            .cloned()
            .unwrap_or(Json::object(vec![]));
        let variants = body
            .get("variants")
            .and_then(Json::as_array)
            .ok_or_else(|| bad_request("invalid_request", "variants array is required"))?;
        if variants.is_empty() || variants.len() > 32 {
            return Err(bad_request(
                "invalid_request",
                "variants must have 1-32 entries",
            ));
        }
        let now = crate::time::now_rfc3339();
        let mut created = Vec::new();
        for variant in variants {
            let variant = &super::with_default_mode(self, variant)?;
            let mut item =
                build_variant(&plan, variant, &base_copy, source_asset_id.as_deref(), &now)?;
            propagate_variant_synthetic(&self.app_data, variant, &mut item);
            let item = validate_references(&plan, item)?;
            let violations = self.collect_violations(&item);
            append_item(&mut plan, &item);
            created.push(Json::object(vec![
                ("item", item),
                ("valid", Json::from(violations.is_empty())),
                ("violations", violations_json(&violations)),
            ]));
        }
        model::update_plan_timestamp(&mut plan, &now);
        store::save_plan(&self.app_data, &plan)?;
        self.notify_changed();
        Ok(Json::object(vec![
            ("plan_id", Json::string(plan_id)),
            ("created", Json::Array(created)),
        ]))
    }

    pub fn export_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        let plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item(&plan, item_id)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        write_bundle(
            &plan,
            item,
            &self.workspace,
            &store::exports_dir(&self.app_data),
        )
    }

    pub fn overview(&self) -> Result<Json, RouteError> {
        let mut plans = Vec::new();
        for summary in store::list_plan_summaries(&self.app_data)? {
            if let Some(plan_id) = summary.get("plan_id").and_then(Json::as_str) {
                plans.push(store::load_plan(&self.app_data, plan_id)?);
            }
        }
        let accounts = crate::studio::accounts::list_accounts(self)?;
        Ok(Json::object(vec![
            ("status", self.status()),
            ("plans", Json::Array(plans)),
            ("accounts", Json::Array(accounts)),
            ("workflows", crate::studio::workflows::templates_json()),
        ]))
    }
}

fn propagate_variant_synthetic(app_data: &std::path::Path, variant: &Json, item: &mut Json) {
    let explicit_false = variant
        .get("copy")
        .and_then(|c| c.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(false);
    crate::studio::provenance::propagate_synthetic_flags(app_data, item, explicit_false);
}

fn build_variant(
    plan: &Json,
    variant: &Json,
    base_copy: &Json,
    source_asset_id: Option<&str>,
    now: &str,
) -> Result<Json, RouteError> {
    reject_unknown(
        variant,
        &[
            "platform",
            "copy",
            "media",
            "account_id",
            "publish_mode",
            "scheduled_for",
            "timezone",
            "variant_of",
        ],
        "variant",
    )?;
    let platform_name = crate::studio::util::string_field(variant, "platform", "variant")?;
    let platform = Platform::parse(&platform_name).ok_or_else(|| {
        bad_request(
            "invalid_platform",
            format!("unsupported platform {platform_name}"),
        )
    })?;
    let copy = variant_copy(variant, base_copy, platform)?;
    let media = match variant.get("media") {
        Some(value) if !matches!(value, Json::Null) => value.clone(),
        _ => default_media(plan, source_asset_id, platform),
    };
    let body = variant_body(variant, platform, copy, media, source_asset_id);
    model::normalize_item(&body, now)
}

fn variant_copy(variant: &Json, base_copy: &Json, platform: Platform) -> Result<Json, RouteError> {
    match variant.get("copy") {
        Some(copy) if copy.as_object().is_some() => Ok(fit::fit_copy(copy, platform)),
        Some(_) => Err(bad_request(
            "invalid_field",
            "variant.copy must be an object",
        )),
        None => Ok(fit::fit_copy(base_copy, platform)),
    }
}

fn variant_body(
    variant: &Json,
    platform: Platform,
    copy: Json,
    media: Json,
    source_asset_id: Option<&str>,
) -> Json {
    let mode = variant
        .get("publish_mode")
        .cloned()
        .unwrap_or_else(|| Json::string("dry_run"));
    let mut body = Json::object(vec![
        ("platform", Json::string(platform.as_str())),
        ("copy", copy),
        ("media", media),
        ("publish_mode", mode),
        ("state", Json::string("draft")),
    ]);
    for key in ["account_id", "scheduled_for", "timezone", "variant_of"] {
        if let Some(value) = variant.get(key) {
            crate::studio::util::set(&mut body, key, value.clone());
        }
    }
    if let Some(asset_id) = source_asset_id {
        crate::studio::util::set(&mut body, "source_asset_id", Json::string(asset_id));
    }
    body
}

fn default_media(plan: &Json, source_asset_id: Option<&str>, platform: Platform) -> Json {
    let Some(asset) = source_asset_id.and_then(|id| model::source_asset(plan, id)) else {
        return Json::Null;
    };
    if platform.spec().adapter == crate::studio::platform::AdapterKind::Text {
        return Json::Null;
    }
    Json::object(vec![
        ("path", asset.get("path").cloned().unwrap_or(Json::Null)),
        ("sha256", asset.get("sha256").cloned().unwrap_or(Json::Null)),
        (
            "duration_us",
            asset.get("duration_us").cloned().unwrap_or(Json::from(0)),
        ),
        (
            "width",
            asset.get("width").cloned().unwrap_or(Json::from(0)),
        ),
        (
            "height",
            asset.get("height").cloned().unwrap_or(Json::from(0)),
        ),
        (
            "file_size_bytes",
            asset
                .get("file_size_bytes")
                .cloned()
                .unwrap_or(Json::from(0)),
        ),
    ])
}
