//! Plan and item operations: CRUD, constraint validation, state transitions,
//! hash-bound approval and multi-platform variant derivation. Every mutating
//! method expects the service ops lock to be held by the caller.

use crate::json::Json;
use crate::sha256::sha256_file;
use crate::studio::platform::{validate_item as platform_validate, violations_json};
use crate::studio::util::{
    RouteError, conflict, error, not_found, reject_unknown, resolve_workspace_path,
};
use crate::studio::{StudioService, model, platform, store};

mod cover;
mod derive;
mod flow;

impl StudioService {
    pub fn create_plan(&self, body: &Json) -> Result<Json, RouteError> {
        let now = crate::time::now_rfc3339();
        let doc = model::new_plan(body, &now)?;
        store::save_plan(&self.app_data, &doc)?;
        self.notify_changed();
        Ok(doc)
    }

    pub fn list_plans(&self) -> Result<Json, RouteError> {
        Ok(Json::Array(store::list_plan_summaries(&self.app_data)?))
    }

    pub fn get_plan(&self, plan_id: &str) -> Result<Json, RouteError> {
        store::load_plan(&self.app_data, plan_id)
    }

    pub fn update_plan(&self, plan_id: &str, patch: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            patch,
            &["campaign", "schedule_policy", "auto_publish"],
            "plan patch",
        )?;
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        if let Some(campaign) = patch.get("campaign") {
            crate::studio::util::set(&mut plan, "campaign", model::new_campaign(Some(campaign))?);
        }
        if let Some(policy) = patch.get("schedule_policy") {
            crate::studio::util::set(
                &mut plan,
                "schedule_policy",
                model::new_schedule_policy(Some(policy))?,
            );
        }
        if let Some(auto) = patch.get("auto_publish") {
            crate::studio::util::set(
                &mut plan,
                "auto_publish",
                model::normalize_auto_publish(Some(auto))?,
            );
        }
        model::update_plan_timestamp(&mut plan, &crate::time::now_rfc3339());
        store::save_plan(&self.app_data, &plan)?;
        self.notify_changed();
        Ok(plan)
    }

    pub fn delete_plan(&self, plan_id: &str) -> Result<Json, RouteError> {
        let result = store::delete_plan(&self.app_data, plan_id)?;
        self.notify_changed();
        Ok(result)
    }

    pub fn add_item(&self, plan_id: &str, body: &Json) -> Result<Json, RouteError> {
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        let now = crate::time::now_rfc3339();
        let body = &with_default_mode(self, body)?;
        let mut item = validate_references(&plan, model::normalize_item(body, &now)?)?;
        let explicit_false = body
            .get("copy")
            .and_then(|c| c.get("altered_or_synthetic_content"))
            .and_then(Json::as_bool)
            == Some(false);
        crate::studio::provenance::propagate_synthetic_flags(
            &self.app_data,
            &mut item,
            explicit_false,
        );
        append_item(&mut plan, &item);
        model::update_plan_timestamp(&mut plan, &now);
        store::save_plan(&self.app_data, &plan)?;
        self.notify_changed();
        Ok(item)
    }

    pub fn get_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        let plan = store::load_plan(&self.app_data, plan_id)?;
        model::find_item(&plan, item_id)
            .cloned()
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))
    }

    pub fn update_item(
        &self,
        plan_id: &str,
        item_id: &str,
        patch: &Json,
    ) -> Result<Json, RouteError> {
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item_mut(&mut plan, item_id)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        let state = model::item_state(item);
        if matches!(state, "publishing" | "published" | "drafted_in_app") {
            return Err(conflict(
                "item_locked",
                format!("item in state {state} cannot be edited"),
            ));
        }
        let now = crate::time::now_rfc3339();
        model::apply_patch(item, patch, &now)?;
        let explicit_false = patch
            .get("copy")
            .and_then(|c| c.get("altered_or_synthetic_content"))
            .and_then(Json::as_bool)
            == Some(false);
        crate::studio::provenance::propagate_synthetic_flags(&self.app_data, item, explicit_false);
        let updated = item.clone();
        validate_references(&plan, updated.clone())?;
        store::save_plan(&self.app_data, &plan)?;
        self.notify_changed();
        Ok(updated)
    }

    pub fn delete_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        let state = model::find_item(&plan, item_id)
            .map(model::item_state)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        if matches!(state, "publishing" | "published" | "drafted_in_app") {
            return Err(conflict("item_locked", "published items cannot be deleted"));
        }
        if let Some(Json::Array(items)) = plan.get_mut("items") {
            items.retain(|item| item.get("item_id").and_then(Json::as_str) != Some(item_id));
        }
        model::update_plan_timestamp(&mut plan, &crate::time::now_rfc3339());
        store::save_plan(&self.app_data, &plan)?;
        self.notify_changed();
        Ok(Json::object(vec![
            ("deleted", Json::from(true)),
            ("item_id", Json::string(item_id)),
        ]))
    }

    pub fn validate_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        let plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item(&plan, item_id)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        let violations = self.collect_violations(item);
        Ok(Json::object(vec![
            ("item_id", Json::string(item_id)),
            ("valid", Json::from(violations.is_empty())),
            ("violations", violations_json(&violations)),
        ]))
    }

    pub(crate) fn collect_violations(&self, item: &Json) -> Vec<platform::Violation> {
        let mut violations = platform_validate(item);
        if crate::studio::provenance::detect_item_synthetic_provenance(&self.app_data, item)
            .is_some()
            && item
                .get("copy")
                .and_then(|c| c.get("altered_or_synthetic_content"))
                .and_then(Json::as_bool)
                != Some(true)
            && !violations
                .iter()
                .any(|v| v.code == "synthetic_disclosure_required")
        {
            let platform_name = item
                .get("platform")
                .and_then(Json::as_str)
                .unwrap_or("platform");
            if matches!(
                platform::Platform::parse(platform_name).map(|p| p.spec().adapter),
                Some(
                    platform::AdapterKind::YouTube
                        | platform::AdapterKind::Instagram
                        | platform::AdapterKind::TikTok
                )
            ) {
                violations.push(platform::Violation {
                    code: "synthetic_disclosure_required".to_string(),
                    field: "copy.altered_or_synthetic_content".to_string(),
                    message: format!(
                        "{platform_name} requires altered_or_synthetic_content = true when synthetic media is present"
                    ),
                });
            }
        }
        let mut media_violations = Vec::new();
        validate_media_files(self, item, &mut media_violations);
        violations.extend(media_violations);
        violations
    }

    fn transition_item<F>(
        &self,
        plan_id: &str,
        item_id: &str,
        action: F,
    ) -> Result<Json, RouteError>
    where
        F: FnOnce(&mut Json) -> Result<(), RouteError>,
    {
        let mut plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item_mut(&mut plan, item_id)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        action(item)?;
        crate::studio::util::set(item, "updated_at", Json::string(crate::time::now_rfc3339()));
        let updated = item.clone();
        model::update_plan_timestamp(&mut plan, &crate::time::now_rfc3339());
        store::save_plan(&self.app_data, &plan)?;
        let state = model::item_state(&updated);
        let _ = store::record_event(
            &self.store,
            plan_id,
            item_id,
            &format!("item {state}"),
            Json::object(vec![("state", Json::string(state))]),
        );
        self.notify_changed();
        Ok(updated)
    }
}

fn clear_provider_attempt(item: &mut Json) {
    if let Some(provider) = item.get_mut("provider") {
        crate::studio::util::set(provider, "next_attempt_at", Json::Null);
        crate::studio::util::set(provider, "last_error", Json::Null);
        crate::studio::util::set(provider, "idempotency_key", Json::Null);
        crate::studio::util::set(provider, "needs_confirmation", Json::from(false));
        crate::studio::util::set(provider, "missed_at", Json::Null);
    }
}

fn validate_references(plan: &Json, item: Json) -> Result<Json, RouteError> {
    if let Some(asset_id) = item.get("source_asset_id").and_then(Json::as_str)
        && model::source_asset(plan, asset_id).is_none()
    {
        return Err(not_found(
            "asset_not_found",
            format!("source asset {asset_id} is not in the plan"),
        ));
    }
    if let Some(variant_of) = item.get("variant_of").and_then(Json::as_str)
        && model::find_item(plan, variant_of).is_none()
    {
        return Err(not_found(
            "variant_source_missing",
            format!("variant_of item {variant_of} does not exist"),
        ));
    }
    Ok(item)
}

fn append_item(plan: &mut Json, item: &Json) {
    if let Some(Json::Array(items)) = plan.get_mut("items") {
        items.push(item.clone());
    }
}

fn constraints_error(violations: &[platform::Violation]) -> RouteError {
    let summary: Vec<String> = violations
        .iter()
        .take(6)
        .map(|v| format!("{}: {} ({})", v.field, v.message, v.code))
        .collect();
    let suffix = if violations.len() > 6 { " …" } else { "" };
    error(
        422,
        "constraints_failed",
        format!(
            "platform constraints failed: {}{suffix}",
            summary.join("; ")
        ),
    )
}

fn validate_media_files(service: &StudioService, item: &Json, out: &mut Vec<platform::Violation>) {
    let Some(media) = item
        .get("media")
        .filter(|value| value.as_object().is_some())
    else {
        return;
    };
    if is_youtube(item) {
        cover::validate_cover_file(service, media, out);
    }
    if let Some(path) = media.get("path").and_then(Json::as_str)
        && !path.is_empty()
    {
        match resolve_workspace_path(&service.workspace, path, "media path") {
            Ok(resolved) => check_hash(media, &resolved, out),
            Err((_, code, message)) => out.push(platform::Violation {
                code,
                field: "media.path".to_string(),
                message,
            }),
        }
    }
    for (index, slide) in media
        .get("slides")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = slide
            .as_str()
            .or_else(|| slide.get("path").and_then(Json::as_str))
            .unwrap_or("");
        if !path.is_empty() && resolve_workspace_path(&service.workspace, path, "slide").is_err() {
            out.push(platform::Violation {
                code: "slide_file_missing".to_string(),
                field: "media.slides".to_string(),
                message: format!("slide {} file is missing in the workspace", index + 1),
            });
        }
    }
}

fn check_hash(media: &Json, resolved: &std::path::Path, out: &mut Vec<platform::Violation>) {
    let Some(expected) = media.get("sha256").and_then(Json::as_str) else {
        return;
    };
    if expected.is_empty() {
        return;
    }
    match sha256_file(resolved) {
        Ok(actual) if actual.eq_ignore_ascii_case(expected.trim_start_matches("sha256:")) => {}
        Ok(_) => out.push(platform::Violation {
            code: "media_hash_mismatch".to_string(),
            field: "media.sha256".to_string(),
            message: "rendered media SHA-256 does not match media.sha256".to_string(),
        }),
        Err(err) => out.push(platform::Violation {
            code: "media_unreadable".to_string(),
            field: "media.path".to_string(),
            message: format!("cannot hash rendered media: {err}"),
        }),
    }
}

fn is_youtube(item: &Json) -> bool {
    item.get("platform")
        .and_then(Json::as_str)
        .is_some_and(|platform| platform.starts_with("youtube"))
}

/// Fill in the publish mode for a new item that did not choose one, so the
/// TikTok Inbox safeguard applies to every creation path.
fn with_default_mode(service: &StudioService, body: &Json) -> Result<Json, RouteError> {
    if body.get("publish_mode").is_some() {
        return Ok(body.clone());
    }
    let platform = body.get("platform").and_then(Json::as_str).unwrap_or("");
    let mode = crate::studio::settings::default_mode_for(service, platform)?;
    let mut filled = body.clone();
    crate::studio::util::set(&mut filled, "publish_mode", Json::string(mode));
    Ok(filled)
}
