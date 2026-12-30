use serde_json::Value;

use crate::model::BotView;
use crate::work::routines::store;
use crate::work::routines::watchers::WatchersView;
use crate::work::schedule::{Cron, Timezone, format_utc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineKind {
    Schedule,
    Trigger,
    Watch,
    Routine,
}

impl RoutineKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Trigger => "trigger",
            Self::Watch => "watch",
            Self::Routine => "routine",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineOutcome {
    pub status: String,
    pub detail: String,
    pub when: String,
    pub run_id: Option<String>,
    pub skipped_occurrences: u64,
    pub store_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineView {
    pub id: String,
    pub title: String,
    pub bot_id: String,
    pub bot_name: String,
    pub kind: RoutineKind,
    pub cadence: String,
    pub next_label: String,
    pub next_error: Option<String>,
    pub outcome: Option<RoutineOutcome>,
    pub paused: bool,
    pub paused_since: Option<String>,
    /// The trigger's path, on a webhook trigger row only.
    pub hook_path: Option<String>,
    /// The last firing is parked on a person's decision or desktop.
    pub waiting_for_you: bool,
}

pub fn build_routines(
    bots: &[BotView],
    records: &[Value],
    watchers: &WatchersView,
    now_epoch: i64,
) -> Vec<RoutineView> {
    let scheduler = store::scheduler_records(records);
    let mut routines = Vec::new();
    for bot in bots {
        schedule_routine(bot, &scheduler, now_epoch, &mut routines);
        trigger_routines(bot, &scheduler, &mut routines);
    }
    watch_routines(bots, watchers, &scheduler, &mut routines);
    routines
}

fn schedule_routine(
    bot: &BotView,
    scheduler: &[&Value],
    now_epoch: i64,
    routines: &mut Vec<RoutineView>,
) {
    let Some(schedule) = &bot.schedule else {
        return;
    };
    if schedule.kind != "cron" {
        return;
    }
    let expression = schedule
        .expression
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    let timezone = schedule
        .timezone
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    if expression.is_empty() || timezone.is_empty() {
        routines.push(simple_routine(
            bot,
            RoutineKind::Schedule,
            format!("schedule:{id}", id = bot.id),
            "cron schedule is missing an expression or timezone".to_string(),
        ));
        return;
    }
    let fingerprint = format!("{expression}|{timezone}");
    let (next_label, next_error) = next_schedule(&expression, &timezone, now_epoch);
    let outcome = latest_outcome(scheduler, "schedule", |raw| {
        store::str_at(raw, "bot_id") == Some(bot.id.as_str())
            && (store::str_at(raw, "fingerprint") == Some(fingerprint.as_str())
                || (store::str_at(raw, "expression") == Some(expression.as_str())
                    && store::str_at(raw, "timezone") == Some(timezone.as_str())))
    });
    routines.push(RoutineView {
        id: format!("schedule:{id}", id = bot.id),
        title: routine_title(bot),
        bot_id: bot.id.clone(),
        bot_name: bot_display(bot),
        kind: RoutineKind::Schedule,
        cadence: format!("cron {expression} · {timezone}"),
        next_label,
        next_error,
        outcome,
        paused: bot.paused,
        paused_since: bot.paused_since.clone(),
        hook_path: None,
        waiting_for_you: false,
    });
}

fn webhook_path(trigger: &crate::model::BotTrigger) -> Option<String> {
    if trigger.kind == "webhook" {
        trigger.path.clone()
    } else {
        None
    }
}

fn trigger_routines(bot: &BotView, scheduler: &[&Value], routines: &mut Vec<RoutineView>) {
    let Some(triggers) = &bot.triggers else {
        return;
    };
    for (index, trigger) in triggers.iter().enumerate() {
        let key = format!("{}:{index}", bot.id);
        let outcome = latest_outcome(scheduler, "trigger", |raw| {
            store::str_at(raw, "bot_id") == Some(bot.id.as_str())
                && store::str_at(raw, "trigger_key") == Some(key.as_str())
        });
        routines.push(RoutineView {
            id: format!("trigger:{key}"),
            title: routine_title(bot),
            bot_id: bot.id.clone(),
            bot_name: bot_display(bot),
            kind: RoutineKind::Trigger,
            cadence: format!("event trigger · {}", trigger_description(trigger)),
            next_label: "on event".to_string(),
            next_error: None,
            outcome,
            paused: bot.paused,
            paused_since: bot.paused_since.clone(),
            hook_path: webhook_path(trigger),
            waiting_for_you: false,
        });
    }
}

fn watch_routines(
    bots: &[BotView],
    watchers: &WatchersView,
    scheduler: &[&Value],
    routines: &mut Vec<RoutineView>,
) {
    for source in &watchers.sources {
        let key = format!("watch:{}:{}", source.bot_id, source.id);
        let outcome = latest_outcome(scheduler, "trigger", |raw| {
            store::str_at(raw, "bot_id") == Some(source.bot_id.as_str())
                && store::str_at(raw, "trigger_key") == Some(key.as_str())
        });
        let source_bot = bots.iter().find(|bot| bot.id == source.bot_id);
        let bot_name = source_bot
            .map(bot_display)
            .unwrap_or_else(|| source.bot_id.clone());
        routines.push(RoutineView {
            id: format!("watch:{key}"),
            title: format!("Watch {}", source.id),
            bot_id: source.bot_id.clone(),
            bot_name,
            kind: RoutineKind::Watch,
            cadence: format!("watcher · {} {}", source.kind, source.path),
            next_label: format!(
                "on change · poll {}s · wake bar {}",
                source.poll_seconds, source.wake_bar
            ),
            next_error: None,
            outcome,
            paused: source_bot.is_some_and(|bot| bot.paused),
            paused_since: source_bot.and_then(|bot| bot.paused_since.clone()),
            hook_path: None,
            waiting_for_you: false,
        });
    }
}

fn simple_routine(bot: &BotView, kind: RoutineKind, id: String, error: String) -> RoutineView {
    RoutineView {
        id,
        title: routine_title(bot),
        bot_id: bot.id.clone(),
        bot_name: bot_display(bot),
        kind,
        cadence: "schedule error".to_string(),
        next_label: String::new(),
        next_error: Some(error),
        outcome: None,
        paused: bot.paused,
        paused_since: bot.paused_since.clone(),
        hook_path: None,
        waiting_for_you: false,
    }
}

fn routine_title(bot: &BotView) -> String {
    let first = bot
        .job_description
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty());
    first
        .map(str::to_string)
        .unwrap_or_else(|| bot_display(bot))
}

fn bot_display(bot: &BotView) -> String {
    if bot.name.trim().is_empty() {
        bot.id.clone()
    } else {
        bot.name.clone()
    }
}

fn trigger_description(trigger: &crate::model::BotTrigger) -> String {
    match trigger.kind.as_str() {
        "email" => match trigger
            .subject_contains
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            Some(needle) => format!("email subject contains \"{needle}\""),
            None => "email arrival (any subject)".to_string(),
        },
        "webhook" => format!("webhook {}", trigger.path.as_deref().unwrap_or("/")),
        "file" => format!("file {}", trigger.path.as_deref().unwrap_or("")),
        "url" => format!("url {}", trigger.url.as_deref().unwrap_or("")),
        other => format!("trigger {other}"),
    }
}

fn next_schedule(expression: &str, timezone: &str, now_epoch: i64) -> (String, Option<String>) {
    let cron = match Cron::parse(expression) {
        Ok(cron) => cron,
        Err(error) => return (String::new(), Some(format!("cron: {error}"))),
    };
    let zone = match Timezone::load(timezone) {
        Ok(zone) => zone,
        Err(error) => return (String::new(), Some(error)),
    };
    match cron.next_after(&zone, now_epoch) {
        Ok(Some(next)) => (
            format!(
                "{} · {} {timezone}",
                format_utc(next),
                zone.local_string(next)
            ),
            None,
        ),
        Ok(None) => ("no upcoming occurrence".to_string(), None),
        Err(error) => (String::new(), Some(error)),
    }
}

fn latest_outcome(
    scheduler: &[&Value],
    family: &str,
    matches: impl Fn(&Value) -> bool,
) -> Option<RoutineOutcome> {
    let family_records: Vec<&Value> = scheduler
        .iter()
        .copied()
        .filter(|record| {
            let reason = store::reason(record);
            reason.starts_with(family) && store::raw(record).is_some_and(&matches)
        })
        .collect();
    let chosen = family_records
        .iter()
        .rev()
        .find(|record| {
            let reason = store::reason(record);
            !reason.ends_with("armed") && !reason.ends_with("attempt")
        })
        .or_else(|| family_records.last())
        .copied()?;
    Some(outcome_from(chosen))
}

fn outcome_from(record: &Value) -> RoutineOutcome {
    let reason = store::reason(record);
    let raw = store::raw(record).unwrap_or(&Value::Null);
    let status = reason
        .split_whitespace()
        .last()
        .unwrap_or(reason)
        .to_string();
    let store_seq = record.get("store_seq").and_then(Value::as_u64).unwrap_or(0);
    let skipped_occurrences = raw
        .get("skipped_occurrences")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let run_id = store::str_at(raw, "run_id")
        .or_else(|| store::str_at(raw, "existing_run_id"))
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let detail = outcome_detail(&status, raw, run_id.as_deref());
    let when = store::str_at(raw, "scheduled_for_local")
        .or_else(|| store::str_at(raw, "scheduled_for"))
        .or_else(|| store::str_at(raw, "fired_at"))
        .or_else(|| store::str_at(raw, "armed_at"))
        .or_else(|| store::str_at(raw, "observed_at"))
        .unwrap_or("")
        .to_string();
    RoutineOutcome {
        status,
        detail,
        when,
        run_id: store::str_at(raw, "run_id")
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .or(run_id),
        skipped_occurrences,
        store_seq,
    }
}

fn outcome_detail(status: &str, raw: &Value, run_id: Option<&str>) -> String {
    let mut text = match status {
        "fired" => match run_id {
            Some(id) => format!("fired → run {id}"),
            None => "fired · no run id recorded".to_string(),
        },
        "skipped" => {
            let reason = store::str_at(raw, "reason").unwrap_or("unspecified");
            let mut line = format!("skipped ({reason})");
            if let Some(existing) = store::str_at(raw, "existing_run_id") {
                let state = store::str_at(raw, "existing_run_state").unwrap_or("unknown");
                line.push_str(&format!(" · existing run {existing} ({state})"));
            }
            line
        }
        "failed" => {
            let reason = store::str_at(raw, "reason").unwrap_or("error");
            let detail = store::str_at(raw, "detail").unwrap_or("");
            if detail.is_empty() {
                format!("failed ({reason})")
            } else {
                format!("failed ({reason}): {detail}")
            }
        }
        "interrupted" => {
            let detail = store::str_at(raw, "outcome_reason")
                .or_else(|| store::str_at(raw, "detail"))
                .unwrap_or("daemon stopped before the attempt finished");
            format!("interrupted: {detail}")
        }
        "armed" => "armed · no run yet".to_string(),
        "attempt" => "attempt started · outcome not recorded".to_string(),
        other => other.to_string(),
    };
    let skipped = raw
        .get("skipped_occurrences")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if skipped > 0 {
        text.push_str(&format!(" · {skipped} missed occurrence(s)"));
    }
    text
}
