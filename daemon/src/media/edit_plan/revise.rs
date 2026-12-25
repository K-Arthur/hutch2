//! Targeted revision diffing for `EditPlan`: applies small edits (e.g., "move
//! zoom 0.5s earlier" or "swap caption emphasis") and reports which segments
//! need re-rendering vs which remain unchanged.

use std::collections::BTreeSet;

use crate::json::Json;
use crate::media::style::{self, hard_no};
use crate::media::util::{bad_request, reject_unknown, set};
use crate::media::{MediaService, RouteError};

use super::store;

impl MediaService {
    pub fn edit_plan_revise(&self, edit_plan_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["base_plan_hash", "changes", "approve_diff", "decided_by"],
            "edit_plan_revise",
        )?;
        let mut plan = store::load_plan(&self.app_data, edit_plan_id)?;
        let current_hash = plan
            .get("plan_hash")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(base) = body.get("base_plan_hash").and_then(Json::as_str)
            && base != current_hash
        {
            return Err((
                409,
                "plan_hash_conflict".to_string(),
                format!("base_plan_hash mismatch: expected {current_hash}"),
            ));
        }
        let changes = body
            .get("changes")
            .and_then(Json::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| bad_request("invalid_diff", "changes array is required"))?;
        let (affected, ranges) = apply_all_changes(&mut plan, changes)?;
        let unchanged = collect_unchanged_segments(&plan, &affected);
        let audit_ok = self.reaudit_plan(&mut plan)?;
        let rev = plan.get("revision").and_then(Json::as_u64).unwrap_or(1) + 1;
        set(&mut plan, "revision", Json::from(rev));
        let new_hash = store::stamp_hash(&mut plan);
        apply_revision_approval(&mut plan, body, &current_hash, &new_hash, audit_ok);
        let diff_summary = build_diff_summary(
            &current_hash,
            &new_hash,
            affected,
            unchanged,
            ranges,
            changes.len(),
        );
        set(&mut plan, "last_diff", diff_summary.clone());
        store::save_plan(&self.app_data, &plan)?;
        Ok(Json::object(vec![("plan", plan), ("diff", diff_summary)]))
    }

    fn reaudit_plan(&self, plan: &mut Json) -> Result<bool, RouteError> {
        let workspace = self.workspace_root()?;
        let style_id = plan.get("style_profile_id").and_then(Json::as_str);
        let profile = style::load_effective_profile(&self.app_data, &workspace, style_id);
        let audit = hard_no::audit_edit_plan(profile.as_ref(), plan);
        let passed = audit.get("passed").and_then(Json::as_bool).unwrap_or(true);
        set(plan, "hard_no_audit", audit);
        Ok(passed)
    }
}

fn apply_all_changes(
    plan: &mut Json,
    changes: &[Json],
) -> Result<(BTreeSet<String>, Vec<Json>), RouteError> {
    let mut affected = BTreeSet::new();
    let mut ranges = Vec::new();
    for change in changes {
        apply_change(plan, change, &mut affected, &mut ranges)?;
    }
    Ok((affected, ranges))
}

fn apply_revision_approval(
    plan: &mut Json,
    body: &Json,
    current_hash: &str,
    new_hash: &str,
    audit_ok: bool,
) {
    let approve_diff = body
        .get("approve_diff")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let anchored = plan.get("last_approved_hash").and_then(Json::as_str) == Some(current_hash);
    if approve_diff && anchored && audit_ok {
        let who = body
            .get("decided_by")
            .and_then(Json::as_str)
            .unwrap_or("user");
        set(plan, "state", Json::string("approved"));
        set(plan, "last_approved_hash", Json::string(new_hash));
        set(
            plan,
            "approval",
            Json::object(vec![
                ("state", Json::string("approved")),
                ("bound_hash", Json::string(new_hash)),
                ("decided_by", Json::string(who)),
                ("decided_at", Json::string(crate::time::now_rfc3339())),
                ("via_revision_diff", Json::from(true)),
            ]),
        );
    } else {
        set(plan, "state", Json::string("awaiting_confirmation"));
        set(plan, "approval", store::pending_approval());
    }
}

fn build_diff_summary(
    base: &str,
    next: &str,
    affected: BTreeSet<String>,
    unchanged: Vec<String>,
    ranges: Vec<Json>,
    count: usize,
) -> Json {
    Json::object(vec![
        ("base_plan_hash", Json::string(base)),
        ("new_plan_hash", Json::string(next)),
        (
            "affected_segments",
            Json::Array(affected.into_iter().map(Json::string).collect()),
        ),
        (
            "unchanged_segments",
            Json::Array(unchanged.into_iter().map(Json::string).collect()),
        ),
        ("affected_ranges_us", Json::Array(ranges)),
        ("change_count", Json::from(count)),
    ])
}

fn apply_change(
    plan: &mut Json,
    change: &Json,
    affected: &mut BTreeSet<String>,
    ranges: &mut Vec<Json>,
) -> Result<(), RouteError> {
    let op = change
        .get("op")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_diff", "change.op is required"))?;
    match op {
        "shift_zoom" => apply_shift_zoom(plan, change, affected, ranges),
        "swap_caption_emphasis" => apply_swap_emphasis(plan, change, affected),
        "update_cut" => apply_update_cut(plan, change, affected, ranges),
        "add_chapter" => apply_add_chapter(plan, change),
        "update_b_roll" => apply_update_b_roll(plan, change, affected),
        "toggle_short" => apply_toggle_short(plan, change),
        other => Err(bad_request(
            "invalid_diff",
            format!("unknown revision diff op {other}"),
        )),
    }
}

fn apply_shift_zoom(
    plan: &mut Json,
    change: &Json,
    affected: &mut BTreeSet<String>,
    ranges: &mut Vec<Json>,
) -> Result<(), RouteError> {
    let zoom_id = change
        .get("zoom_id")
        .and_then(Json::as_str)
        .unwrap_or("zm_01");
    let delta_us = change.get("delta_us").and_then(Json::as_i64).unwrap_or(0);
    let Some(Json::Array(zooms)) = plan.get_mut("zooms_and_punch_ins") else {
        return Err(bad_request("invalid_diff", "plan has no zooms"));
    };
    let Some(item) = zooms
        .iter_mut()
        .find(|z| z.get("zoom_id").and_then(Json::as_str) == Some(zoom_id))
    else {
        return Err(bad_request(
            "invalid_diff",
            format!("zoom {zoom_id} not found"),
        ));
    };
    let old_at = item.get("at_us").and_then(Json::as_u64).unwrap_or(0);
    let new_at = (old_at as i64).saturating_add(delta_us).max(0) as u64;
    let dur = item
        .get("duration_us")
        .and_then(Json::as_u64)
        .unwrap_or(1_500_000);
    set(item, "at_us", Json::from(new_at));
    if let Some(scale) = change.get("scale").and_then(Json::as_f64) {
        set(item, "scale", Json::from(scale));
    }
    let seg = item
        .get("segment_id")
        .and_then(Json::as_str)
        .unwrap_or("seg_01")
        .to_string();
    affected.insert(seg);
    ranges.push(Json::object(vec![
        ("start_us", Json::from(old_at.min(new_at))),
        ("end_us", Json::from(old_at.max(new_at).saturating_add(dur))),
    ]));
    Ok(())
}

fn apply_swap_emphasis(
    plan: &mut Json,
    change: &Json,
    affected: &mut BTreeSet<String>,
) -> Result<(), RouteError> {
    let words = change
        .get("emphasized_caption_words")
        .cloned()
        .ok_or_else(|| {
            bad_request(
                "invalid_diff",
                "swap_caption_emphasis requires emphasized_caption_words",
            )
        })?;
    set(plan, "emphasized_caption_words", words);
    if let Some(seg) = change.get("segment_id").and_then(Json::as_str) {
        affected.insert(seg.to_string());
    } else {
        affected.insert("captions".to_string());
    }
    Ok(())
}

fn apply_update_cut(
    plan: &mut Json,
    change: &Json,
    affected: &mut BTreeSet<String>,
    ranges: &mut Vec<Json>,
) -> Result<(), RouteError> {
    let seg_id = change
        .get("segment_id")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_diff", "update_cut requires segment_id"))?;
    let Some(Json::Array(cuts)) = plan.get_mut("cut_list") else {
        return Err(bad_request("invalid_diff", "plan has no cut_list"));
    };
    let Some(cut) = cuts
        .iter_mut()
        .find(|c| c.get("segment_id").and_then(Json::as_str) == Some(seg_id))
    else {
        return Err(bad_request(
            "invalid_diff",
            format!("segment {seg_id} not found"),
        ));
    };
    for field in ["action", "source_in_us", "source_out_us", "reason"] {
        if let Some(val) = change.get(field) {
            set(cut, field, val.clone());
        }
    }
    affected.insert(seg_id.to_string());
    ranges.push(Json::object(vec![
        (
            "start_us",
            cut.get("timeline_in_us").cloned().unwrap_or(Json::from(0)),
        ),
        (
            "end_us",
            cut.get("timeline_out_us").cloned().unwrap_or(Json::from(0)),
        ),
    ]));
    Ok(())
}

fn apply_add_chapter(plan: &mut Json, change: &Json) -> Result<(), RouteError> {
    let at = change.get("at_us").and_then(Json::as_u64).unwrap_or(0);
    let label = change
        .get("label")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_diff", "add_chapter requires label"))?;
    if let Some(Json::Array(chapters)) = plan.get_mut("chapter_markers") {
        chapters.push(Json::object(vec![
            ("at_us", Json::from(at)),
            ("label", Json::string(label)),
        ]));
        chapters.sort_by_key(|m| m.get("at_us").and_then(Json::as_u64).unwrap_or(0));
    }
    Ok(())
}

fn apply_update_b_roll(
    plan: &mut Json,
    change: &Json,
    affected: &mut BTreeSet<String>,
) -> Result<(), RouteError> {
    let slots = change
        .get("b_roll_slots")
        .cloned()
        .ok_or_else(|| bad_request("invalid_diff", "update_b_roll requires b_roll_slots"))?;
    set(plan, "b_roll_slots", slots);
    affected.insert("b_roll".to_string());
    Ok(())
}

fn apply_toggle_short(plan: &mut Json, change: &Json) -> Result<(), RouteError> {
    let short_id = change
        .get("short_id")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_diff", "toggle_short requires short_id"))?;
    let enabled = change
        .get("enabled")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    if let Some(Json::Array(shorts)) = plan.get_mut("proposed_shorts")
        && let Some(short) = shorts
            .iter_mut()
            .find(|s| s.get("short_id").and_then(Json::as_str) == Some(short_id))
    {
        set(short, "enabled", Json::from(enabled));
    }
    Ok(())
}

fn collect_unchanged_segments(plan: &Json, affected: &BTreeSet<String>) -> Vec<String> {
    plan.get("cut_list")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("segment_id").and_then(Json::as_str))
        .filter(|id| !affected.contains(*id))
        .map(str::to_string)
        .collect()
}
