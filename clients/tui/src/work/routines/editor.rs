//! The routine editor's form and the body it sends. The daemon checks every
//! field; this only shapes what was typed into the routine file's JSON.

use serde_json::{Map, Value, json};

pub const KINDS: [&str; 4] = ["manual", "cron", "every", "at"];
pub const FIELDS: usize = 7;
/// Keys a routine file may carry (`routines/model.rs` ALLOWED); the list's
/// derived fields (`source`, `next_fire_at` …) are never sent back.
const FILE_KEYS: [&str; 13] = [
    "schema_version",
    "id",
    "name",
    "agent",
    "enabled",
    "schedule",
    "stagger_seconds",
    "steps",
    "retry",
    "overlap",
    "missed",
    "created_at",
    "updated_at",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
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
        let schedule = raw.get("schedule").cloned().unwrap_or(Value::Null);
        let kind_name = text(&schedule, "kind");
        let kind = KINDS.iter().position(|k| *k == kind_name).unwrap_or(0);
        let (first, second) = match kind_name.as_str() {
            "cron" => (text(&schedule, "expression"), text(&schedule, "timezone")),
            "every" => (
                schedule
                    .get("seconds")
                    .and_then(Value::as_u64)
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                text(&schedule, "starts_at"),
            ),
            "at" => (text(&schedule, "at"), String::new()),
            _ => (String::new(), String::new()),
        };
        let instruction = raw
            .get("steps")
            .and_then(Value::as_array)
            .and_then(|steps| steps.first())
            .map(|step| text(step, "instruction"))
            .unwrap_or_default();
        Self {
            existing: true,
            id: text(raw, "id"),
            name: text(raw, "name"),
            agent: text(raw, "agent"),
            kind,
            first,
            second,
            instruction,
            field: 1,
            ..Self::default()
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
        object.insert(
            "steps".into(),
            json!([{"kind": "agent_turn", "instruction": self.instruction.trim()}]),
        );
        Ok(Value::Object(object))
    }
}
