//! Routine files as `/v1/routines` returns them, shown on the Routines
//! screen beside each assistant's own schedule. Only rows the daemon marks
//! `source: "routine"` become rows here: an assistant's cron is already a
//! row built from the bot itself, so showing its read-only copy would list
//! it twice.

use serde::Deserialize;
use serde_json::Value;

use crate::model::BotView;
use crate::work::routines::{RoutineKind, RoutineOutcome, RoutineView};

pub const ROW_PREFIX: &str = "routine:";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct RoutineFile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub schedule: Value,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub next_fire_at: Option<String>,
    #[serde(default)]
    pub last_firing: Option<Value>,
    /// The whole entry as the daemon sent it, so an edit keeps the fields
    /// the editor does not show.
    #[serde(skip)]
    pub raw: Value,
}

impl RoutineFile {
    pub fn from_value(value: Value) -> Result<Self, serde_json::Error> {
        let mut file: Self = serde_json::from_value(value.clone())?;
        file.raw = value;
        Ok(file)
    }
}

/// The id the daemon knows a row by, when the row is a routine file.
pub fn file_id(row: &RoutineView) -> Option<&str> {
    if row.kind == RoutineKind::Routine {
        row.id.strip_prefix(ROW_PREFIX)
    } else {
        None
    }
}

pub fn file_rows(files: &[RoutineFile], bots: &[BotView]) -> Vec<RoutineView> {
    files
        .iter()
        .filter(|file| file.source == "routine" && file.editable)
        .map(|file| file_row(file, bots))
        .collect()
}

fn file_row(file: &RoutineFile, bots: &[BotView]) -> RoutineView {
    let bot_name = bots
        .iter()
        .find(|bot| bot.id == file.agent)
        .map(|bot| bot.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(file.agent.as_str())
        .to_string();
    RoutineView {
        id: format!("{ROW_PREFIX}{}", file.id),
        title: if file.name.trim().is_empty() {
            file.id.clone()
        } else {
            file.name.clone()
        },
        bot_id: file.agent.clone(),
        bot_name,
        kind: RoutineKind::Routine,
        cadence: when_cadence(&file.schedule, file.raw.get("triggers")),
        next_label: file.next_fire_at.clone().unwrap_or_default(),
        next_error: None,
        outcome: file.last_firing.as_ref().and_then(outcome),
        paused: !file.enabled,
        paused_since: None,
        hook_path: None,
        waiting_for_you: file
            .last_firing
            .as_ref()
            .and_then(|firing| firing.get("waiting_for_you"))
            .and_then(Value::as_bool)
            == Some(true),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub fn cadence(schedule: &Value) -> String {
    match text(schedule, "kind") {
        Some("cron") => format!(
            "cron {} · {}",
            text(schedule, "expression").unwrap_or("?"),
            text(schedule, "timezone").unwrap_or("?")
        ),
        Some("every") => format!(
            "every {} · from {}",
            interval(schedule.get("seconds").and_then(Value::as_u64).unwrap_or(0)),
            text(schedule, "starts_at").unwrap_or("?")
        ),
        Some("at") => format!("once at {}", text(schedule, "at").unwrap_or("?")),
        Some("manual") => "manual only".to_string(),
        other => format!("unknown schedule ({})", other.unwrap_or("no kind")),
    }
}

fn when_cadence(schedule: &Value, triggers: Option<&Value>) -> String {
    let base = cadence(schedule);
    let extra: Vec<String> = triggers
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|trigger| match text(trigger, "kind") {
            Some("webhook") => Some(format!(
                "webhook /hooks{}",
                text(trigger, "path").unwrap_or("").trim_start_matches('/')
            )),
            Some("watcher") => Some(format!(
                "watcher {}",
                text(trigger, "source_id").unwrap_or("?")
            )),
            _ => None,
        })
        .collect();
    if extra.is_empty() {
        base
    } else if text(schedule, "kind") == Some("manual") {
        extra.join(" · ")
    } else {
        format!("{base} · {}", extra.join(" · "))
    }
}

fn interval(seconds: u64) -> String {
    const DAY: u64 = 86_400;
    if seconds > 0 && seconds.is_multiple_of(DAY) {
        format!("{}d", seconds / DAY)
    } else if seconds > 0 && seconds.is_multiple_of(3600) {
        format!("{}h", seconds / 3600)
    } else if seconds > 0 && seconds.is_multiple_of(60) {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

/// The last firing as the daemon summarized it, with its latest attempt.
fn outcome(firing: &Value) -> Option<RoutineOutcome> {
    if firing.is_null() {
        return None;
    }
    let attempt = firing
        .get("attempts")
        .and_then(Value::as_array)
        .and_then(|attempts| attempts.last());
    let run_id = attempt
        .and_then(|item| text(item, "run_id"))
        .map(str::to_string);
    let mut detail = text(firing, "completion_status")
        .unwrap_or("unknown")
        .to_string();
    if let Some(number) = attempt
        .and_then(|item| item.get("attempt"))
        .and_then(Value::as_u64)
    {
        detail.push_str(&format!(" · attempt {number}"));
    }
    if let Some(run_id) = &run_id {
        detail.push_str(&format!(" · run {run_id}"));
    }
    if let Some(reason) = text(firing, "skip_reason") {
        detail.push_str(&format!(" · {reason}"));
    }
    if let Some(retry_at) = text(firing, "retry_at") {
        detail.push_str(&format!(" · retry at {retry_at}"));
    }
    if firing.get("manual").and_then(Value::as_bool) == Some(true) {
        detail.push_str(" · run now");
    }
    if firing.get("waiting_for_you").and_then(Value::as_bool) == Some(true) {
        detail.push_str(" · waiting for you");
    }
    if text(firing, "trigger_kind") == Some("webhook") {
        detail.push_str(" · webhook");
    } else if text(firing, "trigger_kind") == Some("watcher") {
        detail.push_str(" · watcher");
    }
    Some(RoutineOutcome {
        status: text(firing, "run_status").unwrap_or("unknown").to_string(),
        detail,
        when: text(firing, "scheduled_for").unwrap_or("").to_string(),
        run_id,
        skipped_occurrences: 0,
        store_seq: 0,
    })
}
