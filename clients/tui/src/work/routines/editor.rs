//! The routine editor's form and the body it sends. The daemon checks every
//! field; this only shapes what was typed into the routine file's JSON.
//!
//! Fields 7–19 are the editor's lower half (Figma AI01/AI04 and TUI 60):
//! triggers, wait/condition/notify steps, failure alert threshold and
//! cooldown, retry, overlap, missed runs and conversation/Feed delivery. A
//! new routine omits untouched optional fields so the daemon's defaults apply.

use serde_json::{Map, Value, json};

use super::editor_steps::{
    backoff_text, edit_condition, edit_notify, edit_trigger, edit_wait, format_seconds_as_hours,
    number_or, parse_backoff, schedule_fields, step_field, trigger_field,
};

pub const KINDS: [&str; 4] = ["manual", "cron", "every", "at"];
pub const FIELDS: usize = 20;
/// Keys a routine file may carry (`routines/model.rs` ALLOWED); the list's
/// derived fields (`source`, `next_fire_at` …) are never sent back.
const FILE_KEYS: [&str; 16] = [
    "schema_version",
    "id",
    "name",
    "agent",
    "enabled",
    "schedule",
    "triggers",
    "stagger_seconds",
    "steps",
    "delivery",
    "failure_alert",
    "retry",
    "overlap",
    "missed",
    "created_at",
    "updated_at",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineEdit {
    /// `false` while making a new routine; the id is then editable.
    pub existing: bool,
    pub id: String,
    pub name: String,
    pub agent: String,
    pub kind: usize,
    pub first: String,
    pub second: String,
    pub instruction: String,
    pub field: usize,
    pub error: Option<String>,
    pub preview: Option<String>,
    pub webhook: String,
    pub watcher: String,
    pub wait_seconds: String,
    pub condition_url: String,
    pub notify_text: String,
    pub alert_after: String,
    pub alert_cooldown_hours: String,
    pub retry_attempts: String,
    pub retry_backoff: String,
    pub overlap_skip: bool,
    pub missed_skip: bool,
    pub delivery_conversation: bool,
    pub delivery_feed: bool,
}

impl Default for RoutineEdit {
    fn default() -> Self {
        Self {
            existing: false,
            id: String::new(),
            name: String::new(),
            agent: String::new(),
            kind: 0,
            first: String::new(),
            second: String::new(),
            instruction: String::new(),
            field: 0,
            error: None,
            preview: None,
            webhook: String::new(),
            watcher: String::new(),
            wait_seconds: String::new(),
            condition_url: String::new(),
            notify_text: String::new(),
            alert_after: "3".to_string(),
            alert_cooldown_hours: "6".to_string(),
            retry_attempts: "3".to_string(),
            retry_backoff: "30, 120, 600".to_string(),
            overlap_skip: false,
            missed_skip: false,
            delivery_conversation: true,
            delivery_feed: true,
        }
    }
}

pub(super) fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

pub(super) fn number_text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_u64)
        .map(|number| number.to_string())
        .unwrap_or_default()
}

pub(super) fn first_step<'a>(raw: &'a Value, kind: &str) -> Option<&'a Value> {
    raw.get("steps")
        .and_then(Value::as_array)?
        .iter()
        .find(|step| step.get("kind").and_then(Value::as_str) == Some(kind))
}

fn extra_fields(raw: &Value) -> RoutineEdit {
    let alert = raw.get("failure_alert").cloned().unwrap_or(Value::Null);
    let retry = raw.get("retry").cloned().unwrap_or(Value::Null);
    let delivery = raw.get("delivery").cloned().unwrap_or(Value::Null);
    let missed = raw.get("missed").cloned().unwrap_or(Value::Null);
    RoutineEdit {
        existing: true,
        id: text(raw, "id"),
        name: text(raw, "name"),
        agent: text(raw, "agent"),
        webhook: trigger_field(raw, "webhook", "path"),
        watcher: trigger_field(raw, "watcher", "source_id"),
        wait_seconds: number_or(first_step(raw, "wait").and_then(|s| s.get("seconds")), ""),
        condition_url: step_field(raw, "condition", "url"),
        notify_text: step_field(raw, "notify", "text"),
        alert_after: number_or(alert.get("after_failures"), "3"),
        alert_cooldown_hours: alert
            .get("cooldown_seconds")
            .and_then(Value::as_u64)
            .map(format_seconds_as_hours)
            .unwrap_or_else(|| "6".to_string()),
        retry_attempts: number_or(retry.get("max_attempts"), "3"),
        retry_backoff: backoff_text(&retry),
        overlap_skip: text(raw, "overlap") == "skip",
        missed_skip: missed.get("policy").and_then(Value::as_str) == Some("skip"),
        delivery_conversation: delivery.get("conversation").and_then(Value::as_bool) != Some(false),
        delivery_feed: delivery.get("feed").and_then(Value::as_bool) != Some(false),
        ..RoutineEdit::default()
    }
}

impl RoutineEdit {
    pub fn new(agent: &str) -> Self {
        Self {
            agent: agent.to_string(),
            ..Self::default()
        }
    }

    /// Prefilled from a routine file as `/v1/routines` returned it.
    pub fn from_raw(raw: &Value) -> Self {
        let (kind, first, second) = schedule_fields(raw);
        let extras = extra_fields(raw);
        Self {
            existing: true,
            id: text(raw, "id"),
            name: text(raw, "name"),
            agent: text(raw, "agent"),
            kind,
            first,
            second,
            instruction: first_step(raw, "agent_turn")
                .map(|step| text(step, "instruction"))
                .unwrap_or_default(),
            field: 1,
            ..extras
        }
    }

    pub fn kind_name(&self) -> &'static str {
        KINDS[self.kind % KINDS.len()]
    }

    pub fn cycle_kind(&mut self, step: isize) {
        let len = KINDS.len() as isize;
        self.kind = ((self.kind as isize + step).rem_euclid(len)) as usize;
        self.first.clear();
        self.second.clear();
    }

    /// What the two schedule fields mean for the chosen kind; `None` when
    /// the kind has no such field.
    pub fn labels(&self) -> (Option<&'static str>, Option<&'static str>) {
        match self.kind_name() {
            "cron" => (Some("cron expression"), Some("time zone")),
            "every" => (Some("every (seconds)"), Some("starting at (UTC, optional)")),
            "at" => (Some("once at (UTC)"), None),
            _ => (None, None),
        }
    }

    /// The text the focused field edits, when it takes typing.
    pub fn focused_text(&mut self) -> Option<&mut String> {
        let (first, second) = self.labels();
        match self.field {
            0 if !self.existing => Some(&mut self.id),
            1 => Some(&mut self.name),
            4 if first.is_some() => Some(&mut self.first),
            5 if second.is_some() => Some(&mut self.second),
            6 => Some(&mut self.instruction),
            7 => Some(&mut self.webhook),
            8 => Some(&mut self.watcher),
            9 => Some(&mut self.wait_seconds),
            10 => Some(&mut self.condition_url),
            11 => Some(&mut self.notify_text),
            12 => Some(&mut self.alert_after),
            13 => Some(&mut self.alert_cooldown_hours),
            14 => Some(&mut self.retry_attempts),
            15 => Some(&mut self.retry_backoff),
            _ => None,
        }
    }

    pub fn schedule(&self) -> Result<Value, String> {
        let first = self.first.trim();
        let second = self.second.trim();
        Ok(match self.kind_name() {
            "cron" => json!({"kind": "cron", "expression": first, "timezone": second}),
            "every" => {
                let seconds: u64 = first
                    .parse()
                    .map_err(|_| "every needs a whole number of seconds".to_string())?;
                let mut schedule = json!({"kind": "every", "seconds": seconds});
                if !second.is_empty() {
                    schedule["starts_at"] = json!(second);
                }
                schedule
            }
            "at" => json!({"kind": "at", "at": first}),
            _ => json!({"kind": "manual"}),
        })
    }

    /// The body for POST (new, saved off) or PUT (existing, starting from
    /// the file's own fields so the ones the editor does not show stay).
    pub fn body(&self, raw: Option<&Value>) -> Result<Value, String> {
        let mut object = Map::new();
        if self.existing {
            let raw = raw.ok_or("this routine is no longer listed; reload the screen")?;
            for key in FILE_KEYS {
                if let Some(value) = raw.get(key) {
                    object.insert(key.to_string(), value.clone());
                }
            }
        } else {
            object.insert("id".into(), json!(self.id.trim()));
        }
        object.insert("name".into(), json!(self.name.trim()));
        object.insert("agent".into(), json!(self.agent));
        if !self.existing {
            object.insert("enabled".into(), json!(false));
        }
        object.insert("schedule".into(), self.schedule()?);
        object.insert("steps".into(), self.steps_value(raw)?);
        self.insert_triggers(&mut object, raw)?;
        self.insert_limits(&mut object, raw)?;
        self.insert_delivery(&mut object, raw);
        Ok(Value::Object(object))
    }

    fn steps_value(&self, raw: Option<&Value>) -> Result<Value, String> {
        let mut steps: Vec<Value> = raw
            .and_then(|raw| raw.get("steps"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let instruction = self.instruction.trim();
        if let Some(first) = steps
            .iter_mut()
            .find(|step| step.get("kind").and_then(Value::as_str) == Some("agent_turn"))
        {
            first["instruction"] = json!(instruction);
        } else {
            steps.insert(0, json!({"kind": "agent_turn", "instruction": instruction}));
        }
        edit_wait(&mut steps, self.wait_seconds.trim())?;
        edit_condition(&mut steps, self.condition_url.trim());
        edit_notify(&mut steps, self.notify_text.trim());
        Ok(Value::Array(steps))
    }

    fn insert_triggers(
        &self,
        object: &mut Map<String, Value>,
        raw: Option<&Value>,
    ) -> Result<(), String> {
        let mut triggers: Vec<Value> = raw
            .and_then(|raw| raw.get("triggers"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        edit_trigger(&mut triggers, "webhook", "path", self.webhook.trim());
        edit_trigger(&mut triggers, "watcher", "source_id", self.watcher.trim());
        let had = raw.and_then(|raw| raw.get("triggers")).is_some();
        if had || !triggers.is_empty() {
            object.insert("triggers".into(), Value::Array(triggers));
        }
        Ok(())
    }

    fn insert_limits(
        &self,
        object: &mut Map<String, Value>,
        raw: Option<&Value>,
    ) -> Result<(), String> {
        let after: u32 = self
            .alert_after
            .trim()
            .parse()
            .map_err(|_| "alert after failures must be a whole number".to_string())?;
        let hours: f64 = self
            .alert_cooldown_hours
            .trim()
            .parse()
            .map_err(|_| "alert cooldown must be a number of hours".to_string())?;
        let had_alert = raw.and_then(|raw| raw.get("failure_alert")).is_some();
        let default_alert = after == 3 && (hours - 6.0).abs() < f64::EPSILON;
        if had_alert || !default_alert {
            object.insert(
                "failure_alert".into(),
                json!({"after_failures": after, "cooldown_seconds": (hours * 3600.0).round() as u64}),
            );
        }
        let attempts: u32 = self
            .retry_attempts
            .trim()
            .parse()
            .map_err(|_| "tries must be a whole number".to_string())?;
        let backoff = parse_backoff(self.retry_backoff.trim())?;
        let had_retry = raw.and_then(|raw| raw.get("retry")).is_some();
        if had_retry || attempts != 3 || backoff != [30, 120, 600] {
            object.insert(
                "retry".into(),
                json!({"max_attempts": attempts, "backoff_seconds": backoff}),
            );
        }
        let had_overlap = raw.and_then(|raw| raw.get("overlap")).is_some();
        if had_overlap || self.overlap_skip {
            object.insert(
                "overlap".into(),
                json!(if self.overlap_skip {
                    "skip"
                } else {
                    "queue_one"
                }),
            );
        }
        let had_missed = raw.and_then(|raw| raw.get("missed")).is_some();
        if had_missed || self.missed_skip {
            let late = raw
                .and_then(|raw| raw.pointer("/missed/late_limit_seconds"))
                .and_then(Value::as_u64)
                .unwrap_or(3600);
            object.insert(
                "missed".into(),
                json!({"policy": if self.missed_skip { "skip" } else { "run_latest" }, "late_limit_seconds": late}),
            );
        }
        Ok(())
    }

    fn insert_delivery(&self, object: &mut Map<String, Value>, raw: Option<&Value>) {
        let had = raw.and_then(|raw| raw.get("delivery")).is_some();
        if had || !self.delivery_feed || !self.delivery_conversation {
            object.insert(
                "delivery".into(),
                json!({
                    "conversation": self.delivery_conversation,
                    "feed": self.delivery_feed,
                    "phone": "off",
                    "webhook": "off"
                }),
            );
        }
    }
}
