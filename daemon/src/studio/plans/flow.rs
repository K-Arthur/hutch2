//! Item state transitions: draft, submit, schedule, approve and reschedule.

use crate::json::Json;
use crate::studio::util::{
    RouteError, bad_request, conflict, next_id, optional_bool, optional_string, parse_utc,
    reject_unknown,
};
use crate::studio::{StudioService, model};

use super::{clear_provider_attempt, constraints_error};

impl StudioService {
    pub fn mark_draft(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        self.transition_item(plan_id, item_id, |item| match model::item_state(item) {
            "idea" => {
                model::set_state(item, "draft");
                Ok(())
            }
            "draft" => Ok(()),
            other => Err(conflict(
                "invalid_state",
                format!("cannot mark item draft from {other}"),
            )),
        })
    }

    pub fn submit_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        self.transition_item(plan_id, item_id, |item| {
            if model::item_state(item) != "draft" {
                return Err(conflict(
                    "invalid_state",
                    format!(
                        "submit requires draft state; item is {}",
                        model::item_state(item)
                    ),
                ));
            }
            let violations = self.collect_violations(item);
            if !violations.is_empty() {
                return Err(constraints_error(&violations));
            }
            check_qc_gate(&self.app_data, item)?;
            model::set_state(item, "review");
            Ok(())
        })
    }

    pub fn schedule_item(
        &self,
        plan_id: &str,
        item_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, &["scheduled_for", "timezone"], "schedule request")?;
        self.transition_item(plan_id, item_id, |item| {
            if model::item_state(item) != "review" {
                return Err(conflict(
                    "invalid_state",
                    format!(
                        "schedule requires review state; item is {}",
                        model::item_state(item)
                    ),
                ));
            }
            let slot = optional_string(body, "scheduled_for", "schedule")?
                .or_else(|| {
                    item.get("scheduled_for")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .ok_or_else(|| bad_request("invalid_schedule", "scheduled_for is required"))?;
            parse_utc(&slot).map_err(|_| {
                bad_request(
                    "invalid_schedule",
                    "scheduled_for must be RFC3339 UTC with Z",
                )
            })?;
            let zone = optional_string(body, "timezone", "schedule")?
                .or_else(|| {
                    item.get("timezone")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "UTC".to_string());
            if !model::valid_timezone(&zone) {
                return Err(bad_request(
                    "invalid_schedule",
                    "timezone name is malformed",
                ));
            }
            let violations = self.collect_violations(item);
            if !violations.is_empty() {
                return Err(constraints_error(&violations));
            }
            check_qc_gate(&self.app_data, item)?;
            crate::studio::util::set(item, "scheduled_for", Json::string(&slot));
            crate::studio::util::set(item, "timezone", Json::string(&zone));
            crate::studio::util::set(item, "approval", model::approval_pending());
            let hash = model::compute_content_hash(item);
            crate::studio::util::set(item, "content_hash", Json::string(&hash));
            clear_provider_attempt(item);
            model::set_state(item, "scheduled");
            Ok(())
        })
    }

    pub fn approve_item(
        &self,
        plan_id: &str,
        item_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, &["approved", "decided_by"], "approval request")?;
        let approved = optional_bool(body, "approved", "approval")?.unwrap_or(true);
        let decided_by =
            optional_string(body, "decided_by", "approval")?.unwrap_or_else(|| "user".to_string());
        if decided_by.is_empty()
            || decided_by.chars().count() > 64
            || decided_by.chars().any(char::is_control)
        {
            return Err(bad_request("invalid_field", "decided_by is malformed"));
        }
        self.transition_item(plan_id, item_id, |item| {
            if model::item_state(item) != "scheduled" {
                return Err(conflict(
                    "invalid_state",
                    "schedule the item before approving it",
                ));
            }
            let current = model::compute_content_hash(item);
            let stored = item
                .get("content_hash")
                .and_then(Json::as_str)
                .unwrap_or("");
            if stored != current {
                return Err(conflict(
                    "approval_stale",
                    "item content changed after scheduling; reschedule before approving",
                ));
            }
            let now = crate::time::now_rfc3339();
            let approval = if approved {
                Json::object(vec![
                    ("state", Json::string("approved")),
                    ("approval_id", Json::string(next_id("apr"))),
                    ("bound_hash", Json::string(current)),
                    ("decided_by", Json::string(decided_by.clone())),
                    ("decided_at", Json::string(now)),
                ])
            } else {
                Json::object(vec![
                    ("state", Json::string("denied")),
                    ("approval_id", Json::Null),
                    ("bound_hash", Json::Null),
                    ("decided_by", Json::string(decided_by.clone())),
                    ("decided_at", Json::string(now)),
                ])
            };
            crate::studio::util::set(item, "approval", approval);
            Ok(())
        })
    }

    pub fn reschedule_item(
        &self,
        plan_id: &str,
        item_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, &["scheduled_for", "timezone"], "reschedule request")?;
        let slot = optional_string(body, "scheduled_for", "reschedule")?
            .ok_or_else(|| bad_request("invalid_schedule", "scheduled_for is required"))?;
        parse_utc(&slot).map_err(|_| {
            bad_request(
                "invalid_schedule",
                "scheduled_for must be RFC3339 UTC with Z",
            )
        })?;
        self.transition_item(plan_id, item_id, |item| {
            let state = model::item_state(item);
            if !matches!(state, "missed" | "failed" | "scheduled" | "review") {
                return Err(conflict(
                    "invalid_state",
                    format!("cannot reschedule item in state {state}"),
                ));
            }
            let violations = self.collect_violations(item);
            if !violations.is_empty() {
                return Err(constraints_error(&violations));
            }
            let zone = optional_string(body, "timezone", "reschedule")?
                .or_else(|| {
                    item.get("timezone")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "UTC".to_string());
            if !model::valid_timezone(&zone) {
                return Err(bad_request(
                    "invalid_schedule",
                    "timezone name is malformed",
                ));
            }
            crate::studio::util::set(item, "scheduled_for", Json::string(&slot));
            crate::studio::util::set(item, "timezone", Json::string(&zone));
            crate::studio::util::set(item, "approval", model::approval_pending());
            let hash = model::compute_content_hash(item);
            crate::studio::util::set(item, "content_hash", Json::string(&hash));
            clear_provider_attempt(item);
            model::set_state(item, "scheduled");
            Ok(())
        })
    }
}

fn check_qc_gate(app_data: &std::path::Path, item: &Json) -> Result<(), RouteError> {
    let qc_id = item
        .get("media")
        .and_then(|m| m.get("qc_id"))
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty());
    let Some(qc_id) = qc_id else {
        return Ok(());
    };
    let report = crate::media::qc::load_qc_report(app_data, qc_id)?;
    let ready = report
        .get("ready_for_delivery")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    if !ready {
        return Err(conflict(
            "delivery_check_failed",
            format!("QC report {qc_id} is not ready_for_delivery; resolve blocking findings first"),
        ));
    }
    Ok(())
}
