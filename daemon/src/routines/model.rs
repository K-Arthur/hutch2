//! Routine definitions: what fires, when, for which agent, and what happens
//! when a firing fails. Parse and validate only; the file store, the
//! scheduler integration and the projections live beside this module.
//!
//! A routine is person-owned configuration. Agents cannot create or change
//! one: there is no bridge tool for it, and ZeroClaw's own scheduler tools are
//! never offered (see `provider/zeroclaw.rs`).

use crate::json::Json;
use crate::versions::ROUTINE_CONFIG_VERSION;

pub const MAX_NAME: usize = 80;
pub const MAX_INSTRUCTION: usize = 8_000;
pub const MAX_ID: usize = 64;
pub const MIN_EVERY_SECONDS: u64 = 60;
pub const MAX_EVERY_SECONDS: u64 = 31 * 24 * 3600;
pub const MAX_STAGGER_SECONDS: u32 = 3_600;
pub const MAX_ATTEMPTS: u32 = 5;
pub const DEFAULT_BACKOFF: [u32; 3] = [30, 120, 600];
pub const DEFAULT_LATE_LIMIT: u32 = 3_600;
const ALLOWED: &[&str] = &[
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutineSchedule {
    Manual,
    Cron {
        expression: String,
        timezone: String,
    },
    Every {
        seconds: u64,
        starts_at: String,
    },
    At {
        at: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    AgentTurn { instruction: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub backoff_seconds: Vec<u32>,
}

impl RetryPolicy {
    /// The wait before attempt `next` (2 or later); the last step repeats.
    pub fn backoff_before(&self, next: u32) -> u32 {
        let index = (next.saturating_sub(2) as usize).min(self.backoff_seconds.len() - 1);
        self.backoff_seconds[index]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlap {
    /// Skip the firing while the agent is busy or a firing already waits.
    Skip,
    /// Let one firing wait in the agent's routine conversation.
    QueueOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissedPolicy {
    RunLatest,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub policy: MissedPolicy,
    pub late_limit_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub agent: String,
    pub enabled: bool,
    pub schedule: RoutineSchedule,
    pub stagger_seconds: u32,
    pub steps: Vec<Step>,
    pub retry: RetryPolicy,
    pub overlap: Overlap,
    pub missed: Missed,
    pub created_at: String,
    pub updated_at: String,
}

/// A validation failure tied to the field the editor should mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub code: &'static str,
    pub field: String,
    pub message: String,
}

impl FieldError {
    pub fn new(code: &'static str, field: &str, message: impl Into<String>) -> Self {
        Self {
            code,
            field: field.to_string(),
            message: message.into(),
        }
    }

    fn invalid(field: &str, message: impl Into<String>) -> Self {
        Self::new("invalid_field", field, message)
    }
}

/// Parses a routine body. `now` fills `created_at`, `updated_at` and an
/// `every` schedule's missing `starts_at`, so the same body read twice keeps
/// the times it was saved with.
pub fn parse(value: &Json, now: &str) -> Result<Routine, FieldError> {
    let object = value
        .as_object()
        .ok_or_else(|| FieldError::invalid("", "a routine must be an object"))?;
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !ALLOWED.contains(&key.as_str()))
    {
        return Err(FieldError::new(
            "field_not_supported",
            key,
            format!("{key} is not a routine field"),
        ));
    }
    if let Some(version) = value.get("schema_version")
        && version.as_str() != Some(ROUTINE_CONFIG_VERSION)
    {
        return Err(FieldError::invalid(
            "schema_version",
            format!("schema_version must be {ROUTINE_CONFIG_VERSION}"),
        ));
    }
    let routine = Routine {
        id: id(value)?,
        name: bounded_text(value, "name", MAX_NAME)?,
        agent: agent(value)?,
        enabled: optional_bool(value, "enabled", false)?,
        schedule: super::schedule_parse::parse(value.get("schedule"), now)?,
        stagger_seconds: bounded_u32(value, "stagger_seconds", 0, MAX_STAGGER_SECONDS, 0)?,
        steps: steps(value.get("steps"))?,
        retry: retry(value.get("retry"))?,
        overlap: overlap(value.get("overlap"))?,
        missed: missed(value.get("missed"))?,
        created_at: stamp(value, "created_at", now)?,
        updated_at: stamp(value, "updated_at", now)?,
    };
    Ok(routine)
}

fn id(value: &Json) -> Result<String, FieldError> {
    let text = string(value, "id")?;
    if text.len() > MAX_ID {
        return Err(FieldError::invalid(
            "id",
            format!("id is longer than {MAX_ID}"),
        ));
    }
    crate::bots::config::validate_bot_id(&text)
        .map_err(|error| FieldError::invalid("id", error.replace("bot id", "routine id")))?;
    Ok(text)
}

fn agent(value: &Json) -> Result<String, FieldError> {
    let text = string(value, "agent")?;
    crate::bots::config::validate_bot_id(&text)
        .map_err(|error| FieldError::invalid("agent", error))?;
    Ok(text)
}

fn string(value: &Json, key: &str) -> Result<String, FieldError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| FieldError::invalid(key, format!("{key} must be a string")))
}

fn bounded_text(value: &Json, key: &str, limit: usize) -> Result<String, FieldError> {
    let text = string(value, key)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(FieldError::invalid(key, format!("{key} must not be empty")));
    }
    if trimmed.chars().count() > limit {
        return Err(FieldError::invalid(
            key,
            format!("{key} is longer than {limit} characters"),
        ));
    }
    Ok(trimmed.to_string())
}

fn optional_bool(value: &Json, key: &str, default: bool) -> Result<bool, FieldError> {
    match value.get(key) {
        None => Ok(default),
        Some(item) => item
            .as_bool()
            .ok_or_else(|| FieldError::invalid(key, format!("{key} must be true or false"))),
    }
}

pub(super) fn bounded_u32(
    value: &Json,
    key: &str,
    min: u32,
    max: u32,
    default: u32,
) -> Result<u32, FieldError> {
    let Some(item) = value.get(key) else {
        return Ok(default);
    };
    item.as_u32()
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| {
            FieldError::invalid(
                key,
                format!("{key} must be a whole number from {min} to {max}"),
            )
        })
}

fn stamp(value: &Json, key: &str, now: &str) -> Result<String, FieldError> {
    match value.get(key) {
        None => Ok(now.to_string()),
        Some(item) => {
            let text = item
                .as_str()
                .ok_or_else(|| FieldError::invalid(key, format!("{key} must be a time")))?;
            crate::scheduler::parse_utc(text)
                .map(|_| text.to_string())
                .map_err(|_| {
                    FieldError::invalid(key, format!("{key} must be an RFC 3339 UTC time"))
                })
        }
    }
}

fn steps(value: Option<&Json>) -> Result<Vec<Step>, FieldError> {
    let items = value
        .and_then(Json::as_array)
        .ok_or_else(|| FieldError::invalid("steps", "steps must be a list"))?;
    if items.len() != 1 {
        return Err(FieldError::new(
            "steps_not_supported",
            "steps",
            "a routine has exactly one ask-the-agent step for now; wait and notify steps come later",
        ));
    }
    let step = &items[0];
    let kind = step.get("kind").and_then(Json::as_str).unwrap_or("");
    if kind != "agent_turn" {
        return Err(FieldError::new(
            "steps_not_supported",
            "steps[0].kind",
            format!("step kind {kind:?} is not supported; use agent_turn"),
        ));
    }
    if let Some((key, _)) = step.as_object().and_then(|object| {
        object
            .iter()
            .find(|(key, _)| key != "kind" && key != "instruction")
    }) {
        return Err(FieldError::new(
            "field_not_supported",
            &format!("steps[0].{key}"),
            format!("{key} is not a step field"),
        ));
    }
    let instruction = bounded_text(step, "instruction", MAX_INSTRUCTION)
        .map_err(|error| FieldError::invalid("steps[0].instruction", error.message))?;
    Ok(vec![Step::AgentTurn { instruction }])
}

fn retry(value: Option<&Json>) -> Result<RetryPolicy, FieldError> {
    let default = RetryPolicy {
        max_attempts: 3,
        backoff_seconds: DEFAULT_BACKOFF.to_vec(),
    };
    let Some(value) = value else {
        return Ok(default);
    };
    let max_attempts = bounded_u32(value, "max_attempts", 1, MAX_ATTEMPTS, 3)
        .map_err(|error| FieldError::invalid("retry.max_attempts", error.message))?;
    let backoff_seconds = match value.get("backoff_seconds") {
        None => default.backoff_seconds,
        Some(list) => backoff(list)?,
    };
    Ok(RetryPolicy {
        max_attempts,
        backoff_seconds,
    })
}

fn backoff(list: &Json) -> Result<Vec<u32>, FieldError> {
    let message = "backoff_seconds must list 1 to 5 waits of 10 to 86400 seconds";
    let items = list
        .as_array()
        .filter(|items| (1..=5).contains(&items.len()))
        .ok_or_else(|| FieldError::invalid("retry.backoff_seconds", message))?;
    items
        .iter()
        .map(|item| {
            item.as_u32()
                .filter(|seconds| (10..=86_400).contains(seconds))
                .ok_or_else(|| FieldError::invalid("retry.backoff_seconds", message))
        })
        .collect()
}

fn overlap(value: Option<&Json>) -> Result<Overlap, FieldError> {
    match value.map(Json::as_str) {
        None | Some(Some("queue_one")) => Ok(Overlap::QueueOne),
        Some(Some("skip")) => Ok(Overlap::Skip),
        _ => Err(FieldError::invalid(
            "overlap",
            "overlap must be skip or queue_one",
        )),
    }
}

fn missed(value: Option<&Json>) -> Result<Missed, FieldError> {
    let Some(value) = value else {
        return Ok(Missed {
            policy: MissedPolicy::RunLatest,
            late_limit_seconds: DEFAULT_LATE_LIMIT,
        });
    };
    let policy = match value.get("policy").map(Json::as_str) {
        None | Some(Some("run_latest")) => MissedPolicy::RunLatest,
        Some(Some("skip")) => MissedPolicy::Skip,
        _ => {
            return Err(FieldError::invalid(
                "missed.policy",
                "missed.policy must be run_latest or skip",
            ));
        }
    };
    let late_limit_seconds = bounded_u32(
        value,
        "late_limit_seconds",
        60,
        7 * 24 * 3600,
        DEFAULT_LATE_LIMIT,
    )
    .map_err(|error| FieldError::invalid("missed.late_limit_seconds", error.message))?;
    Ok(Missed {
        policy,
        late_limit_seconds,
    })
}
