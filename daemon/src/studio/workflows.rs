//! Built-in creator/editor workflow presets and the structured workflow runner.
//! A run creates a campaign plan, derives platform variants, validates them,
//! moves valid items through draft → review → scheduled slots (pending the
//! explicit approval gate) and records each stage on the plan.

use crate::json::Json;
use crate::studio::util::{RouteError, optional_string, reject_unknown};
use crate::studio::{StudioService, model, store};

mod input;
use input::{
    derive_input, find_template, plan_input, schedule_input, variants_input, workflow_metadata,
};

pub(super) const TEMPLATE_STAGES: [&str; 6] = [
    "Script",
    "Shotlist",
    "Rough cut",
    "Captioned short",
    "Platform captions",
    "Schedule draft",
];

pub fn templates_json() -> Json {
    Json::Array(vec![
        template(
            "launch_pipeline",
            "Long video → multi-platform launch",
            "Script → Shotlist → Rough cut → Captioned short → Platform captions → Schedule draft",
            &[
                "youtube_short",
                "instagram_reel",
                "tiktok_video",
                "x_post",
                "linkedin_post",
                "bluesky_post",
            ],
        ),
        template(
            "shorts_repurpose",
            "Long video → short-form set",
            "Source → Hook list → Vertical cut → Captions → Schedule shorts",
            &["youtube_short", "instagram_reel", "tiktok_video"],
        ),
        template(
            "weekly_calendar",
            "Weekly content calendar",
            "Ideas → Draft week → Review batch → Schedule → Publish with approval",
            &["youtube_short", "instagram_reel", "x_post", "linkedin_post"],
        ),
        template(
            "export_fallback",
            "Zero-cloud export bundle",
            "Draft → Validate → Export Bundle → Manual checklist",
            &[
                "youtube_long",
                "youtube_short",
                "instagram_reel",
                "tiktok_video",
            ],
        ),
    ])
}

fn template(id: &str, name: &str, description: &str, platforms: &[&str]) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("name", Json::string(name)),
        ("description", Json::string(description)),
        (
            "stages",
            Json::Array(
                TEMPLATE_STAGES
                    .iter()
                    .map(|stage| Json::string(*stage))
                    .collect(),
            ),
        ),
        (
            "default_platforms",
            Json::Array(
                platforms
                    .iter()
                    .map(|platform| Json::string(*platform))
                    .collect(),
            ),
        ),
        ("default_publish_mode", Json::string("dry_run")),
        ("requires_approval", Json::from(true)),
    ])
}

impl StudioService {
    pub fn list_workflows(&self) -> Json {
        templates_json()
    }

    pub fn run_workflow(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &[
                "template",
                "campaign",
                "source_asset",
                "source_assets",
                "base_copy",
                "variants",
                "platforms",
                "schedule",
                "schedule_policy",
                "auto_publish",
            ],
            "workflow run",
        )?;
        let template_id = optional_string(body, "template", "workflow")?
            .unwrap_or_else(|| "launch_pipeline".to_string());
        let template_meta = find_template(&template_id)?;
        let now = crate::time::now_rfc3339();
        let mut plan = model::new_plan(&plan_input(body, &template_meta)?, &now)?;
        let plan_id = plan
            .get("plan_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let variants = variants_input(body, &template_meta)?;
        let derive_body = derive_input(body, &plan, &variants);
        let schedule = schedule_input(body)?;
        let workflow_meta = workflow_metadata(&template_id, &template_meta, &now);
        crate::studio::util::set(&mut plan, "workflow", workflow_meta);
        store::save_plan(&self.app_data, &plan)?;
        let created = self.derive_and_collect(&plan_id, &derive_body)?;
        let items =
            self.advance_variants(&plan_id, &created, variants.as_slice(), schedule.as_ref())?;
        let final_plan = store::load_plan(&self.app_data, &plan_id)?;
        self.notify_changed();
        Ok(Json::object(vec![
            ("plan_id", Json::string(&plan_id)),
            ("template", Json::string(&template_id)),
            ("items", Json::Array(items)),
            ("plan", final_plan),
        ]))
    }

    fn derive_and_collect(
        &self,
        plan_id: &str,
        derive_body: &Json,
    ) -> Result<Vec<Json>, RouteError> {
        let derived = self.derive_variants(plan_id, derive_body)?;
        Ok(derived
            .get("created")
            .and_then(Json::as_array)
            .map(|items| items.to_vec())
            .unwrap_or_default())
    }

    fn advance_variants(
        &self,
        plan_id: &str,
        created: &[Json],
        variants: &[Json],
        schedule: Option<&(String, u64, String)>,
    ) -> Result<Vec<Json>, RouteError> {
        let mut out = Vec::new();
        for (index, entry) in created.iter().enumerate() {
            let mut item = entry.get("item").cloned().unwrap_or(Json::Null);
            let valid = entry.get("valid").and_then(Json::as_bool).unwrap_or(false);
            let item_id = item
                .get("item_id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            if valid {
                item = self.submit_item(plan_id, &item_id)?;
                let explicit = variants
                    .get(index)
                    .and_then(|variant| variant.get("scheduled_for"))
                    .and_then(Json::as_str)
                    .map(str::to_string);
                let slot = explicit.or_else(|| {
                    schedule.and_then(|(start, interval, zone)| {
                        crate::studio::schedule_time::add_schedule_slot(
                            start, *interval, index, zone,
                        )
                    })
                });
                if let Some(slot) = slot {
                    let zone = schedule
                        .map(|(_, _, zone)| zone.clone())
                        .unwrap_or_else(|| "UTC".to_string());
                    item = self.schedule_item(
                        plan_id,
                        &item_id,
                        &Json::object(vec![
                            ("scheduled_for", Json::string(slot)),
                            ("timezone", Json::string(zone)),
                        ]),
                    )?;
                }
            }
            crate::studio::util::set(&mut item, "valid", Json::from(valid));
            if let Some(violations) = entry.get("violations") {
                crate::studio::util::set(&mut item, "violations", violations.clone());
            }
            out.push(item);
        }
        let valid_count = created
            .iter()
            .filter(|entry| entry.get("valid").and_then(Json::as_bool) == Some(true))
            .count();
        self.mark_workflow_stages(plan_id, valid_count, created.len());
        Ok(out)
    }

    fn mark_workflow_stages(&self, plan_id: &str, valid: usize, total: usize) {
        let Ok(mut plan) = store::load_plan(&self.app_data, plan_id) else {
            return;
        };
        let Some(workflow) = plan.get_mut("workflow") else {
            return;
        };
        let Some(Json::Array(stages)) = workflow.get_mut("stages") else {
            return;
        };
        for (index, stage) in stages.iter_mut().enumerate() {
            let status = if index == 0 {
                "complete"
            } else if index == 5 {
                if valid == 0 {
                    "blocked"
                } else {
                    "scheduled_pending_approval"
                }
            } else if valid == 0 && index >= 2 {
                "needs_fix"
            } else {
                "complete"
            };
            crate::studio::util::set(stage, "status", Json::string(status));
        }
        crate::studio::util::set(workflow, "valid_items", Json::from(valid));
        crate::studio::util::set(workflow, "total_items", Json::from(total));
        let _ = store::save_plan(&self.app_data, &plan);
    }
}
