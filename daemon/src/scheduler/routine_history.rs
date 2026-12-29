//! Routine history projected from the scheduler records: one entry per
//! occurrence (a firing), with each attempt and step under it. Nothing here
//! is stored twice; the records are the history.

use crate::json::Json;
use crate::routines::model::Routine;

use super::records::{self, raw, scheduler_records, text};
use super::routine_records;

/// The routine's firings, newest first, at most `limit`.
pub(crate) fn firings(records: &[Json], routine: &Routine, limit: usize) -> Vec<Json> {
    let mine = routine_records::of_routine(records, &routine.id);
    let mut order: Vec<String> = Vec::new();
    for record in &mine {
        if let Some(firing) = raw(record).and_then(|raw| text(raw, "firing"))
            && !order.iter().any(|seen| seen == firing)
        {
            order.push(firing.to_string());
        }
    }
    order
        .iter()
        .rev()
        .take(limit)
        .map(|firing| firing_view(&mine, firing, routine))
        .collect()
}

#[derive(Default)]
struct View {
    scheduled_for: String,
    manual: bool,
    trigger_kind: String,
    run_status: &'static str,
    completion: &'static str,
    skip_reason: Option<String>,
    retry_at: Option<String>,
    run_id: Option<String>,
    attempt: u32,
    max_attempts: u32,
    attempts: Vec<Json>,
}

fn firing_view(mine: &[&Json], firing: &str, routine: &Routine) -> Json {
    let mut view = View {
        run_status: "starting",
        completion: "pending",
        ..View::default()
    };
    for record in mine {
        let Some(raw) = raw(record) else { continue };
        if text(raw, "firing") != Some(firing) {
            continue;
        }
        apply(&mut view, record, raw);
    }
    let steps = step_views(mine, firing, routine);
    let deliveries = delivery_views(mine, firing);
    let waiting = steps
        .iter()
        .find(|step| step.get("status").and_then(Json::as_str) == Some("waiting_for_you"));
    let approval_id = waiting.and_then(|step| step.get("approval_id").cloned());
    let run_id = view.run_id.or_else(|| last_attempt_run_id(mine, firing));
    Json::object(vec![
        ("firing", Json::string(firing)),
        ("scheduled_for", Json::string(&view.scheduled_for)),
        ("manual", Json::from(view.manual)),
        (
            "trigger_kind",
            Json::string(if view.trigger_kind.is_empty() {
                if view.manual { "manual" } else { "schedule" }
            } else {
                view.trigger_kind.as_str()
            }),
        ),
        ("run_status", Json::string(view.run_status)),
        ("completion_status", Json::string(view.completion)),
        ("skip_reason", Json::from(view.skip_reason)),
        ("retry_at", Json::from(view.retry_at)),
        ("run_id", Json::from(run_id)),
        ("attempt", Json::from(view.attempt.max(1))),
        ("max_attempts", Json::from(view.max_attempts.max(1))),
        ("waiting_for_you", Json::from(waiting.is_some())),
        ("approval_id", Json::from(approval_id)),
        ("steps", Json::Array(steps)),
        ("deliveries", Json::Array(deliveries)),
        ("attempts", Json::Array(view.attempts)),
    ])
}

/// Notification and failure-alert deliveries recorded for this firing.
fn delivery_views(mine: &[&Json], firing: &str) -> Vec<Json> {
    mine.iter()
        .filter_map(|record| {
            if record.get("reason").and_then(Json::as_str) != Some(records::ROUTINE_DELIVERY) {
                return None;
            }
            let raw = raw(record)?;
            if text(raw, "firing") != Some(firing) && text(raw, "alert_firing") != Some(firing) {
                return None;
            }
            let field = |key: &str| raw.get(key).cloned().unwrap_or(Json::Null);
            Some(Json::object(vec![
                ("kind", field("kind")),
                ("target", field("target")),
                ("status", field("status")),
                ("step_index", field("step_index")),
                ("delivered_at", field("delivered_at")),
                ("title", field("title")),
                ("code", field("code")),
            ]))
        })
        .collect()
}

fn last_attempt_run_id(mine: &[&Json], firing: &str) -> Option<String> {
    let mut found = None;
    for record in mine {
        let Some(raw) = raw(record) else { continue };
        if text(raw, "firing") != Some(firing) {
            continue;
        }
        if let Some(run_id) = text(raw, "run_id") {
            found = Some(run_id.to_string());
        }
    }
    found
}

fn step_views(mine: &[&Json], firing: &str, routine: &Routine) -> Vec<Json> {
    routine
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| step_view(mine, firing, index as u32, step))
        .collect()
}

fn step_view(
    mine: &[&Json],
    firing: &str,
    index: u32,
    step: &crate::routines::model::Step,
) -> Json {
    let latest = mine.iter().rev().find_map(|record| {
        if record.get("reason").and_then(Json::as_str) != Some(records::ROUTINE_STEP) {
            return None;
        }
        let raw = raw(record)?;
        (text(raw, "firing") == Some(firing) && routine_records::step_index_of(raw) == index)
            .then_some(raw)
    });
    let status = match latest.and_then(|raw| text(raw, "status")) {
        Some("done") => "done",
        Some("skipped") => "skipped",
        Some("failed") => "failed",
        Some("waiting_for_you") => "waiting_for_you",
        Some("waiting") => "waiting",
        Some("running") => "running",
        _ => "queued",
    };
    let field = |key: &str| {
        latest
            .and_then(|raw| raw.get(key))
            .cloned()
            .unwrap_or(Json::Null)
    };
    let label = latest
        .and_then(|raw| text(raw, "label"))
        .map(str::to_string)
        .unwrap_or_else(|| step.label());
    Json::object(vec![
        ("index", Json::from(index)),
        ("kind", Json::string(step.kind())),
        ("label", Json::string(label)),
        ("status", Json::string(status)),
        ("started_at", field("started_at")),
        ("finished_at", field("finished_at")),
        ("available_at", field("available_at")),
        ("run_id", field("run_id")),
        ("approval_id", field("approval_id")),
        ("outcome", field("outcome")),
        ("code", field("code")),
        ("detail", field("detail")),
        ("changed", field("changed")),
        ("url", field("url")),
        ("side_effects_possible", field("side_effects_possible")),
    ])
}

fn apply(view: &mut View, record: &Json, raw: &Json) {
    let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
    if view.scheduled_for.is_empty() {
        view.scheduled_for = text(raw, "scheduled_for").unwrap_or("").to_string();
    }
    view.manual |= raw.get("manual").and_then(Json::as_bool) == Some(true);
    if let Some(kind) = text(raw, "trigger_kind") {
        view.trigger_kind = kind.to_string();
    }
    if let Some(run_id) = text(raw, "run_id") {
        view.run_id = Some(run_id.to_string());
    }
    if let Some(attempt) = raw.get("attempt").and_then(Json::as_u32) {
        view.attempt = view.attempt.max(attempt);
        if let Some(max) = raw.get("max_attempts").and_then(Json::as_u32) {
            view.max_attempts = view.max_attempts.max(max);
        }
        if is_attempt_record(reason) {
            attempt_entry(view, raw, reason);
        }
    }
    apply_reason(view, raw, reason);
}

fn is_attempt_record(reason: &str) -> bool {
    matches!(
        reason,
        records::ROUTINE_ATTEMPT
            | records::ROUTINE_FIRED
            | records::ROUTINE_QUEUED
            | records::ROUTINE_SKIPPED
            | records::ROUTINE_FAILED
            | records::ROUTINE_INTERRUPTED
            | records::ROUTINE_FINISHED
    )
}

fn apply_reason(view: &mut View, raw: &Json, reason: &str) {
    match reason {
        records::ROUTINE_ATTEMPT => {
            view.run_status = "starting";
            view.completion = "pending";
            view.retry_at = None;
        }
        records::ROUTINE_FIRED => {
            view.run_status = "fired";
            view.completion = "pending";
            view.retry_at = None;
        }
        records::ROUTINE_QUEUED => {
            view.run_status = "queued";
            view.completion = "pending";
            view.retry_at = None;
        }
        records::ROUTINE_SKIPPED => {
            view.skip_reason = text(raw, "reason").map(str::to_string);
            view.run_status = "skipped";
            view.completion = "none";
        }
        records::ROUTINE_FAILED => {
            view.run_status = "failed";
            view.completion = "failed";
        }
        records::ROUTINE_INTERRUPTED => {
            view.run_status = "interrupted";
            view.completion = "unknown";
        }
        records::ROUTINE_RETRY => {
            view.retry_at = text(raw, "retry_at").map(str::to_string);
            view.run_status = "retrying";
            view.completion = "pending";
        }
        records::ROUTINE_FINISHED => {
            if view.run_status == "starting" {
                view.run_status = "fired";
            }
            view.completion = completion_word(text(raw, "completion_status"));
        }
        _ => {}
    }
}

fn completion_word(value: Option<&str>) -> &'static str {
    match value {
        Some("succeeded") => "succeeded",
        Some("failed") => "failed",
        Some("skipped") => "skipped",
        _ => "unknown",
    }
}

fn attempt_entry(view: &mut View, raw: &Json, reason: &str) {
    let attempt = raw.get("attempt").and_then(Json::as_u32).unwrap_or(1);
    let entry = Json::object(vec![
        ("attempt", Json::from(attempt)),
        (
            "firing_id",
            Json::from(text(raw, "firing_id").map(str::to_string)),
        ),
        ("record", Json::string(reason)),
        (
            "status",
            Json::from(text(raw, "status").map(str::to_string)),
        ),
        (
            "run_id",
            Json::from(text(raw, "run_id").map(str::to_string)),
        ),
        (
            "run_state",
            Json::from(text(raw, "run_state").map(str::to_string)),
        ),
        (
            "code",
            Json::from(
                text(raw, "code")
                    .or(text(raw, "reason"))
                    .map(str::to_string),
            ),
        ),
        (
            "side_effects_possible",
            raw.get("side_effects_possible")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "at",
            Json::from(
                text(raw, "finished_at")
                    .or(text(raw, "evaluated_at"))
                    .map(str::to_string),
            ),
        ),
    ]);
    view.attempts.push(entry);
}

/// An assistant's own cron schedule (`BotConfig.schedule`) read the same
/// way: each firing is one attempt, and run outcomes are not settled here.
pub(crate) fn assistant_firings(records: &[Json], bot_id: &str, limit: usize) -> Vec<Json> {
    let mut items: Vec<Json> = scheduler_records(records)
        .into_iter()
        .filter_map(|record| {
            let raw = raw(record)?;
            if text(raw, "bot_id") != Some(bot_id) || raw.get("routine_id").is_some() {
                return None;
            }
            let reason = record.get("reason").and_then(Json::as_str)?;
            let run_status = match reason {
                records::SCHEDULE_FIRED => "fired",
                records::SCHEDULE_QUEUED => "queued",
                records::SCHEDULE_SKIPPED => "skipped",
                records::SCHEDULE_FAILED => "failed",
                records::SCHEDULE_INTERRUPTED => "interrupted",
                _ => return None,
            };
            Some(Json::object(vec![
                (
                    "firing",
                    Json::from(text(raw, "firing_id").map(str::to_string)),
                ),
                (
                    "scheduled_for",
                    Json::from(text(raw, "scheduled_for").map(str::to_string)),
                ),
                ("manual", Json::from(false)),
                ("run_status", Json::string(run_status)),
                ("completion_status", Json::string("not_tracked")),
                (
                    "skip_reason",
                    Json::from(text(raw, "reason").map(str::to_string)),
                ),
                (
                    "run_id",
                    Json::from(text(raw, "run_id").map(str::to_string)),
                ),
            ]))
        })
        .collect();
    items.reverse();
    items.truncate(limit);
    items
}
