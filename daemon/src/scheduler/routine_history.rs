//! Routine history projected from the scheduler records: one entry per
//! occurrence (a firing), with each attempt under it. Nothing here is stored
//! twice; the records are the history.

use crate::json::Json;

use super::records::{self, raw, scheduler_records, text};
use super::routine_records;

/// The routine's firings, newest first, at most `limit`.
pub(crate) fn firings(records: &[Json], routine_id: &str, limit: usize) -> Vec<Json> {
    let mine = routine_records::of_routine(records, routine_id);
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
        .map(|firing| firing_view(&mine, firing))
        .collect()
}

#[derive(Default)]
struct View {
    scheduled_for: String,
    manual: bool,
    run_status: &'static str,
    completion: &'static str,
    skip_reason: Option<String>,
    retry_at: Option<String>,
    attempts: Vec<Json>,
}

fn firing_view(mine: &[&Json], firing: &str) -> Json {
    let mut view = View::default();
    for record in mine {
        let Some(raw) = raw(record) else { continue };
        if text(raw, "firing") != Some(firing) {
            continue;
        }
        apply(&mut view, record, raw);
    }
    Json::object(vec![
        ("firing", Json::string(firing)),
        ("scheduled_for", Json::string(&view.scheduled_for)),
        ("manual", Json::from(view.manual)),
        ("run_status", Json::string(view.run_status)),
        ("completion_status", Json::string(view.completion)),
        ("skip_reason", Json::from(view.skip_reason)),
        ("retry_at", Json::from(view.retry_at)),
        ("attempts", Json::Array(view.attempts)),
    ])
}

fn apply(view: &mut View, record: &Json, raw: &Json) {
    let reason = record.get("reason").and_then(Json::as_str).unwrap_or("");
    if view.scheduled_for.is_empty() {
        view.scheduled_for = text(raw, "scheduled_for").unwrap_or("").to_string();
    }
    view.manual |= raw.get("manual").and_then(Json::as_bool) == Some(true);
    let (run_status, completion) = match reason {
        records::ROUTINE_ATTEMPT => ("starting", "pending"),
        records::ROUTINE_FIRED => ("fired", "pending"),
        records::ROUTINE_QUEUED => ("queued", "pending"),
        records::ROUTINE_SKIPPED => {
            view.skip_reason = text(raw, "reason").map(str::to_string);
            ("skipped", "none")
        }
        records::ROUTINE_FAILED => ("failed", "failed"),
        records::ROUTINE_INTERRUPTED => ("interrupted", "unknown"),
        records::ROUTINE_RETRY => {
            view.retry_at = text(raw, "retry_at").map(str::to_string);
            view.run_status = "retrying";
            view.completion = "pending";
            return;
        }
        records::ROUTINE_FINISHED => {
            view.completion = completion_word(text(raw, "completion_status"));
            attempt_entry(view, raw, reason);
            return;
        }
        _ => return,
    };
    view.run_status = run_status;
    view.completion = completion;
    view.retry_at = None;
    attempt_entry(view, raw, reason);
}

fn completion_word(value: Option<&str>) -> &'static str {
    match value {
        Some("succeeded") => "succeeded",
        Some("failed") => "failed",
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
