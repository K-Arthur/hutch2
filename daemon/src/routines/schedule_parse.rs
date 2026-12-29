//! Parsing and serialising a routine's schedule: manual, cron in a time
//! zone, every N seconds from a start, or once at a time.

use crate::json::Json;
use crate::scheduler::{Cron, Timezone, parse_utc};

use super::model::{FieldError, MAX_EVERY_SECONDS, MIN_EVERY_SECONDS, RoutineSchedule};

pub fn parse(value: Option<&Json>, now: &str) -> Result<RoutineSchedule, FieldError> {
    let Some(value) = value else {
        return Err(FieldError::new(
            "invalid_field",
            "schedule",
            "schedule is required",
        ));
    };
    let kind = value.get("kind").and_then(Json::as_str).unwrap_or("");
    match kind {
        "manual" => {
            only(value, &["kind"])?;
            Ok(RoutineSchedule::Manual)
        }
        "cron" => cron(value),
        "every" => every(value, now),
        "at" => at(value),
        _ => Err(FieldError::new(
            "invalid_field",
            "schedule.kind",
            "schedule.kind must be manual, cron, every or at",
        )),
    }
}

fn only(value: &Json, allowed: &[&str]) -> Result<(), FieldError> {
    let extra = value.as_object().and_then(|object| {
        object
            .iter()
            .find(|(key, _)| !allowed.contains(&key.as_str()))
    });
    match extra {
        Some((key, _)) => Err(FieldError::new(
            "field_not_supported",
            &format!("schedule.{key}"),
            format!("{key} is not a field of this schedule kind"),
        )),
        None => Ok(()),
    }
}

fn text<'a>(value: &'a Json, key: &str) -> Result<&'a str, FieldError> {
    value.get(key).and_then(Json::as_str).ok_or_else(|| {
        FieldError::new(
            "invalid_field",
            &format!("schedule.{key}"),
            format!("schedule.{key} must be a string"),
        )
    })
}

fn cron(value: &Json) -> Result<RoutineSchedule, FieldError> {
    only(value, &["kind", "expression", "timezone"])?;
    let expression = text(value, "expression")?.trim().to_string();
    let timezone = text(value, "timezone")?.trim().to_string();
    Cron::parse(&expression)
        .map_err(|error| FieldError::new("invalid_cron", "schedule.expression", error))?;
    Timezone::load(&timezone)
        .map_err(|error| FieldError::new("unknown_tz", "schedule.timezone", error))?;
    Ok(RoutineSchedule::Cron {
        expression,
        timezone,
    })
}

fn every(value: &Json, now: &str) -> Result<RoutineSchedule, FieldError> {
    only(value, &["kind", "seconds", "starts_at"])?;
    let seconds = value
        .get("seconds")
        .and_then(Json::as_u64)
        .filter(|seconds| (MIN_EVERY_SECONDS..=MAX_EVERY_SECONDS).contains(seconds))
        .ok_or_else(|| {
            FieldError::new(
                "invalid_field",
                "schedule.seconds",
                format!("schedule.seconds must be from {MIN_EVERY_SECONDS} to {MAX_EVERY_SECONDS}"),
            )
        })?;
    let starts_at = match value.get("starts_at") {
        None => now.to_string(),
        Some(_) => utc(value, "starts_at")?,
    };
    Ok(RoutineSchedule::Every { seconds, starts_at })
}

fn at(value: &Json) -> Result<RoutineSchedule, FieldError> {
    only(value, &["kind", "at"])?;
    Ok(RoutineSchedule::At {
        at: utc(value, "at")?,
    })
}

fn utc(value: &Json, key: &str) -> Result<String, FieldError> {
    let raw = text(value, key)?;
    parse_utc(raw).map(|_| raw.to_string()).map_err(|_| {
        FieldError::new(
            "invalid_field",
            &format!("schedule.{key}"),
            format!("schedule.{key} must be an RFC 3339 UTC time such as 2026-12-28T09:00:00Z"),
        )
    })
}

pub fn to_json(schedule: &RoutineSchedule) -> Json {
    match schedule {
        RoutineSchedule::Manual => Json::object(vec![("kind", Json::string("manual"))]),
        RoutineSchedule::Cron {
            expression,
            timezone,
        } => Json::object(vec![
            ("kind", Json::string("cron")),
            ("expression", Json::string(expression)),
            ("timezone", Json::string(timezone)),
        ]),
        RoutineSchedule::Every { seconds, starts_at } => Json::object(vec![
            ("kind", Json::string("every")),
            ("seconds", Json::from(*seconds)),
            ("starts_at", Json::string(starts_at)),
        ]),
        RoutineSchedule::At { at } => {
            Json::object(vec![("kind", Json::string("at")), ("at", Json::string(at))])
        }
    }
}

/// What a firing's cursor is keyed on: a changed schedule starts fresh from
/// its own arming time instead of catching up on the old one.
pub fn fingerprint(schedule: &RoutineSchedule) -> String {
    match schedule {
        RoutineSchedule::Manual => "manual".to_string(),
        RoutineSchedule::Cron {
            expression,
            timezone,
        } => format!("cron|{expression}|{timezone}"),
        RoutineSchedule::Every { seconds, starts_at } => format!("every|{seconds}|{starts_at}"),
        RoutineSchedule::At { at } => format!("at|{at}"),
    }
}
