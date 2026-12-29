//! A routine file's history (Figma AI06): each firing with when it was,
//! what started it, what came of it and which attempt, from
//! `GET /v1/routines/{id}/runs`, and the last thirty days counted.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::real_routine_files::{last_result, routine_id};

const TIMEOUT: Duration = Duration::from_secs(5);
const LIMIT: u32 = 100;
const THIRTY_DAYS: i64 = 30 * 86_400;
const MAY_HAVE_ACTED: &str = "It may have gone through, so Hutch will not try it again by itself.";

pub fn history(client: &DaemonClient, row_id: &str) -> Result<Value, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    history_at(client, row_id, now)
}

pub fn history_at(client: &DaemonClient, row_id: &str, now: i64) -> Result<Value, String> {
    let id = routine_id(row_id)?;
    let routine = client.get(&format!("/v1/routines/{id}"), TIMEOUT)?;
    let max = routine
        .pointer("/retry/max_attempts")
        .and_then(Value::as_u64);
    let firings = match client.get(&format!("/v1/routines/{id}/runs?limit={LIMIT}"), TIMEOUT)? {
        Value::Array(items) => items,
        _ => {
            return Err(
                "The daemon sent the routine history in a shape this app does not understand."
                    .to_string(),
            );
        }
    };
    Ok(json!({
        "items": firings.iter().map(|firing| item(firing, max)).collect::<Vec<_>>(),
        "last_30_days": counts(&firings, now),
    }))
}

fn last_attempt(firing: &Value) -> Option<&Value> {
    firing
        .get("attempts")
        .and_then(Value::as_array)
        .and_then(|attempts| attempts.last())
}

fn item(firing: &Value, max: Option<u64>) -> Value {
    let result = last_result(firing).unwrap_or(Value::Null);
    let attempt = last_attempt(firing);
    let number = attempt
        .and_then(|a| a.get("attempt"))
        .and_then(Value::as_u64);
    let acted = firing
        .get("attempts")
        .and_then(Value::as_array)
        .is_some_and(|attempts| {
            attempts
                .iter()
                .any(|a| a.get("side_effects_possible").and_then(Value::as_bool) == Some(true))
        });
    let unknown = result.get("result").and_then(Value::as_str) == Some("Result unknown");
    let note = if unknown && acted {
        Some(MAY_HAVE_ACTED.to_string())
    } else if let Some(code) = attempt.and_then(|a| a.get("code")).and_then(Value::as_str) {
        Some(code.to_string())
    } else {
        // The attempt has its own column; only a skip reason adds to it.
        result
            .get("detail")
            .and_then(Value::as_str)
            .filter(|detail| detail.starts_with("skipped:"))
            .map(str::to_string)
    };
    json!({
        "firing": firing.get("firing"),
        "when": firing.get("scheduled_for"),
        "started_by": if firing.get("manual").and_then(Value::as_bool) == Some(true) { "You · Run now" } else { "Schedule" },
        "result": result,
        "attempt": number.map(|n| match max {
            Some(max) => format!("{n} of {max}"),
            None => n.to_string(),
        }),
        "note": note,
        "warn": unknown && acted,
        "run_id": attempt.and_then(|a| a.get("run_id")).cloned().unwrap_or(Value::Null),
    })
}

fn counts(firings: &[Value], now: i64) -> Value {
    let recent: Vec<&Value> = firings
        .iter()
        .filter(|firing| {
            firing
                .get("scheduled_for")
                .and_then(Value::as_str)
                .and_then(epoch)
                .is_some_and(|at| now - at <= THIRTY_DAYS)
        })
        .collect();
    let word = |firing: &&Value, key: &str| {
        last_result(firing)
            .and_then(|r| r.get(key).and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default()
    };
    let count = |test: &dyn Fn(&&Value) -> bool| recent.iter().filter(|f| test(f)).count();
    json!({
        "runs": recent.len(),
        "succeeded": count(&|f| word(f, "result") == "Succeeded"),
        "failed": count(&|f| word(f, "run") == "Failed"),
        "unknown": count(&|f| word(f, "result") == "Result unknown"),
        "skipped": count(&|f| word(f, "run") == "Skipped"),
    })
}

/// Seconds since 1970 for `YYYY-MM-DDTHH:MM:SSZ`, the form the daemon writes.
fn epoch(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20 || bytes[4] != b'-' || bytes[10] != b'T' || bytes[19] != b'Z' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
#[path = "real_routine_history_tests.rs"]
mod tests;
