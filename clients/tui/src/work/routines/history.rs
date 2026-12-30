//! A routine's firings, newest first, as `GET /v1/routines/{id}/runs`
//! returns them, written out as plain lines for the history overlay.

use serde_json::Value;

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub fn history_lines(firings: &Value) -> Vec<String> {
    let Some(items) = firings.as_array() else {
        return vec!["history unavailable: the daemon did not return a list".to_string()];
    };
    if items.is_empty() {
        return vec!["No firings yet.".to_string()];
    }
    let mut lines = Vec::new();
    for firing in items {
        lines.push(firing_line(firing));
        for step in firing
            .get("steps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            lines.push(format!("    {}", step_line(step)));
        }
        for delivery in firing
            .get("deliveries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            lines.push(format!("    {}", delivery_line(delivery)));
        }
        for attempt in latest_per_attempt(firing) {
            lines.push(format!("    {}", attempt_line(attempt)));
        }
        lines.push(String::new());
    }
    lines.pop();
    lines
}

fn firing_line(firing: &Value) -> String {
    let manual = firing.get("manual").and_then(Value::as_bool) == Some(true);
    let mut line = format!(
        "{} · {} · {} · {}",
        text(firing, "scheduled_for").unwrap_or("time not recorded"),
        if manual { "run now" } else { "scheduled" },
        text(firing, "run_status").unwrap_or("unknown"),
        text(firing, "completion_status").unwrap_or("unknown"),
    );
    if let Some(reason) = text(firing, "skip_reason") {
        line.push_str(&format!(" · {reason}"));
    }
    if let Some(retry_at) = text(firing, "retry_at") {
        line.push_str(&format!(" · retry at {retry_at}"));
    }
    line
}

fn delivery_line(delivery: &Value) -> String {
    let mut line = format!(
        "delivery · {} · {} · {}",
        text(delivery, "kind").unwrap_or("notify"),
        text(delivery, "target").unwrap_or("?"),
        text(delivery, "status").unwrap_or("unknown")
    );
    if let Some(code) = text(delivery, "code") {
        line.push_str(&format!(" · {code}"));
    }
    line
}

fn step_line(step: &Value) -> String {
    let index = step.get("index").and_then(Value::as_u64).unwrap_or(0) + 1;
    let mut line = format!(
        "step {index} · {} · {}",
        text(step, "label").or(text(step, "kind")).unwrap_or("step"),
        text(step, "status").unwrap_or("queued")
    );
    if let Some(code) = text(step, "code") {
        line.push_str(&format!(" · {code}"));
    }
    if let Some(detail) = text(step, "detail") {
        line.push_str(&format!(" · {detail}"));
    }
    if let Some(run_id) = text(step, "run_id") {
        line.push_str(&format!(" · run {run_id}"));
    }
    if let Some(approval) = text(step, "approval_id") {
        line.push_str(&format!(" · approval {approval}"));
    }
    line
}

/// Each attempt's newest record, in attempt order: the record that closes an
/// attempt says the most, and the ones before it add nothing.
fn latest_per_attempt(firing: &Value) -> Vec<&Value> {
    let mut latest: Vec<(u64, &Value)> = Vec::new();
    let records = firing.get("attempts").and_then(Value::as_array);
    for record in records.into_iter().flatten() {
        let number = record.get("attempt").and_then(Value::as_u64).unwrap_or(1);
        match latest.iter_mut().find(|(seen, _)| *seen == number) {
            Some(entry) => entry.1 = record,
            None => latest.push((number, record)),
        }
    }
    latest.into_iter().map(|(_, record)| record).collect()
}

fn attempt_line(attempt: &Value) -> String {
    let number = attempt.get("attempt").and_then(Value::as_u64).unwrap_or(1);
    let mut line = format!(
        "attempt {number} · {}",
        text(attempt, "status").unwrap_or("unknown")
    );
    if let Some(run_id) = text(attempt, "run_id") {
        line.push_str(&format!(" · run {run_id}"));
    }
    if let Some(state) = text(attempt, "run_state") {
        line.push_str(&format!(" · {state}"));
    }
    if let Some(code) = text(attempt, "code") {
        line.push_str(&format!(" · {code}"));
    }
    match attempt
        .get("side_effects_possible")
        .and_then(Value::as_bool)
    {
        Some(true) => line.push_str(" · may have changed something, not retried"),
        Some(false) => line.push_str(" · no side effects possible"),
        None => {}
    }
    line
}
