//! Plan-before-cut enforcement gate, approval handler, and `cut-and-render`
//! playbook execution.

use std::sync::Arc;

use crate::json::Json;
use crate::media::style::{self, hard_no};
use crate::media::util::{error, optional_string, reject_unknown, set};
use crate::media::{MediaService, RouteError, project};

use super::store;

impl MediaService {
    pub fn edit_plan_get(&self, edit_plan_id: &str) -> Result<Json, RouteError> {
        store::load_plan(&self.app_data, edit_plan_id)
    }

    pub fn edit_plan_list(&self, project_id: Option<&str>) -> Result<Json, RouteError> {
        store::list_plans(&self.app_data, project_id).map(Json::Array)
    }

    pub fn edit_plan_approve(&self, edit_plan_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["decided_by", "approved"], "edit_plan_approve")?;
        let mut plan = store::load_plan(&self.app_data, edit_plan_id)?;
        let approved = body.get("approved").and_then(Json::as_bool).unwrap_or(true);
        let decided_by = optional_string(body, "decided_by", "edit_plan_approve")?
            .unwrap_or_else(|| "user".to_string());
        let workspace = self.workspace_root()?;
        let profile = style::load_effective_profile(
            &self.app_data,
            &workspace,
            plan.get("style_profile_id").and_then(Json::as_str),
        );
        let audit = hard_no::audit_edit_plan(profile.as_ref(), &plan);
        let passed = audit.get("passed").and_then(Json::as_bool).unwrap_or(true);
        set(&mut plan, "hard_no_audit", audit.clone());
        let hash = store::stamp_hash(&mut plan);
        if approved && !passed {
            store::save_plan(&self.app_data, &plan)?;
            return Err(error(
                409,
                "hard_no_violation",
                format!("blocked by hard_no: {audit}"),
            ));
        }
        stamp_decision(&mut plan, approved, &decided_by, &hash);
        store::save_plan(&self.app_data, &plan)?;
        let _ = self.store.append_session_unmapped(
            "studio",
            "hutch:studio",
            "edit plan decision",
            Json::object(vec![
                ("edit_plan_id", Json::string(edit_plan_id)),
                ("approved", Json::from(approved)),
                ("plan_hash", Json::string(&hash)),
            ]),
        );
        Ok(plan)
    }

    pub fn cut_and_render(
        self: &Arc<Self>,
        edit_plan_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &[
                "output",
                "overwrite",
                "options",
                "revision_diff",
                "export_nle",
            ],
            "cut_and_render",
        )?;
        let effective = self.load_or_revise_plan(edit_plan_id, body)?;
        if !store::approval_bound(&effective) {
            return Err(error(
                409,
                "edit_plan_not_approved",
                format!("plan {edit_plan_id} not approved"),
            ));
        }
        let project_id = effective
            .get("project_id")
            .and_then(Json::as_str)
            .ok_or_else(|| error(400, "invalid_edit_plan", "project_id missing"))?
            .to_string();
        self.apply_plan_to_project(&project_id, &effective)?;
        let nle_result = if body.get("export_nle").and_then(Json::as_bool) == Some(true) {
            Some(self.export_nle(
                &project_id,
                &Json::object(vec![("edit_plan_id", Json::string(edit_plan_id))]),
            )?)
        } else {
            None
        };
        let render_body = build_cut_render_body(edit_plan_id, body);
        let job = self.submit_render(&project_id, &render_body, None)?;
        Ok(build_cut_response(
            edit_plan_id,
            &effective,
            job,
            nle_result,
        ))
    }

    fn load_or_revise_plan(&self, edit_plan_id: &str, body: &Json) -> Result<Json, RouteError> {
        if let Some(diff) = body.get("revision_diff") {
            let mut rev_body = diff.clone();
            set(&mut rev_body, "approve_diff", Json::from(true));
            let revised = self.edit_plan_revise(edit_plan_id, &rev_body)?;
            return revised
                .get("plan")
                .cloned()
                .ok_or_else(|| error(500, "edit_plan_failed", "missing revised plan"));
        }
        store::load_plan(&self.app_data, edit_plan_id)
    }

    fn apply_plan_to_project(&self, project_id: &str, plan: &Json) -> Result<(), RouteError> {
        let _guard = crate::media::lock(&self.project_lock);
        if let Some(chapters) = plan
            .get("chapter_markers")
            .filter(|v| v.as_array().is_some())
        {
            let op = Json::object(vec![
                ("type", Json::string("set_markers")),
                ("markers", chapters.clone()),
            ]);
            project::apply_project_op(&self.app_data, project_id, &op, None)?;
        }
        if let Some(zooms) = plan.get("zooms_and_punch_ins").and_then(Json::as_array)
            && !zooms.is_empty()
        {
            let doc = project::load_project(&self.app_data, project_id)?;
            if let Some(first_clip_id) = first_video_clip_id(&doc) {
                let keyframes: Vec<Json> = zooms
                    .iter()
                    .map(|z| {
                        Json::object(vec![
                            ("at_us", z.get("at_us").cloned().unwrap_or(Json::from(0))),
                            (
                                "focus_x",
                                z.get("focus_x").cloned().unwrap_or(Json::from(0.5)),
                            ),
                            (
                                "focus_y",
                                z.get("focus_y").cloned().unwrap_or(Json::from(0.5)),
                            ),
                            ("zoom", z.get("scale").cloned().unwrap_or(Json::from(1.1))),
                        ])
                    })
                    .collect();
                let op = Json::object(vec![
                    ("type", Json::string("set_reframe")),
                    ("clip_id", Json::string(first_clip_id)),
                    ("mode", Json::string("center")),
                    ("keyframes", Json::Array(keyframes)),
                ]);
                project::apply_project_op(&self.app_data, project_id, &op, None)?;
            }
        }
        Ok(())
    }
}

pub fn check_render_gate(
    app_data: &std::path::Path,
    project_id: &str,
    kind: &str,
    edit_plan_id: Option<&str>,
) -> Result<(), RouteError> {
    if let Some(id) = edit_plan_id {
        let plan = store::load_plan(app_data, id)?;
        if !store::approval_bound(&plan) {
            return Err(error(
                409,
                "edit_plan_not_approved",
                format!("edit plan {id} is not approved or its hash is stale"),
            ));
        }
        return Ok(());
    }
    if kind != "final" {
        return Ok(());
    }
    let plans = store::list_plans(app_data, Some(project_id))?;
    if plans.is_empty() {
        return Ok(());
    }
    if plans.iter().any(store::approval_bound) {
        return Ok(());
    }
    Err(error(
        409,
        "edit_plan_not_approved",
        format!("project {project_id} has unapproved EditPlan(s); approve before final render"),
    ))
}

fn segment_plan_summary(plan: &Json) -> (Json, Json) {
    if let Some(diff) = plan.get("last_diff") {
        let rerender = diff
            .get("affected_segments")
            .cloned()
            .unwrap_or_else(|| Json::Array(Vec::new()));
        let reused = diff
            .get("unchanged_segments")
            .cloned()
            .unwrap_or_else(|| Json::Array(Vec::new()));
        return (rerender, reused);
    }
    let all: Vec<Json> = plan
        .get("cut_list")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("segment_id").cloned())
        .collect();
    (Json::Array(all), Json::Array(Vec::new()))
}

fn first_video_clip_id(doc: &Json) -> Option<String> {
    doc.get("tracks")?
        .as_array()?
        .iter()
        .find(|t| t.get("kind").and_then(Json::as_str) == Some("video"))?
        .get("clips")?
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .map(str::to_string)
}

fn stamp_decision(plan: &mut Json, approved: bool, decided_by: &str, hash: &str) {
    let now = crate::time::now_rfc3339();
    if approved {
        set(plan, "state", Json::string("approved"));
        set(plan, "last_approved_hash", Json::string(hash));
        set(
            plan,
            "approval",
            Json::object(vec![
                ("state", Json::string("approved")),
                ("bound_hash", Json::string(hash)),
                ("decided_by", Json::string(decided_by)),
                ("decided_at", Json::string(now)),
            ]),
        );
    } else {
        set(plan, "state", Json::string("awaiting_confirmation"));
        set(
            plan,
            "approval",
            Json::object(vec![
                ("state", Json::string("denied")),
                ("bound_hash", Json::Null),
                ("decided_by", Json::string(decided_by)),
                ("decided_at", Json::string(now)),
            ]),
        );
    }
}

fn build_cut_render_body(edit_plan_id: &str, body: &Json) -> Json {
    let mut entries = vec![
        ("kind".to_string(), Json::string("final")),
        ("edit_plan_id".to_string(), Json::string(edit_plan_id)),
    ];
    for key in ["output", "overwrite", "options"] {
        if let Some(val) = body.get(key) {
            entries.push((key.to_string(), val.clone()));
        }
    }
    Json::Object(entries)
}

fn build_cut_response(edit_plan_id: &str, plan: &Json, job: Json, nle: Option<Json>) -> Json {
    let (rerender, reused) = segment_plan_summary(plan);
    let mut response = vec![
        ("edit_plan_id", Json::string(edit_plan_id)),
        (
            "plan_hash",
            plan.get("plan_hash").cloned().unwrap_or(Json::Null),
        ),
        ("rerender_segments", rerender),
        ("reused_segments", reused),
        ("job", job),
    ];
    if let Some(nle_val) = nle {
        response.push(("nle_export", nle_val));
    }
    Json::object(response)
}
