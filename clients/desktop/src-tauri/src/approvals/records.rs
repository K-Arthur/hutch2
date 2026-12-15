use serde_json::Value;

pub fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

pub fn text_or(value: &Value, key: &str) -> String {
    text(value, key).unwrap_or_default()
}

pub fn nested_text(value: &Value, parent: &str, key: &str) -> Option<String> {
    value
        .get(parent)
        .and_then(|item| item.get(key))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn events(detail: &Value) -> &[Value] {
    array(detail, "events")
}

pub fn find_request<'a>(detail: &'a Value, approval_id: &str) -> Option<&'a Value> {
    events(detail).iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some("approval.requested")
            && event
                .get("payload")
                .and_then(|payload| payload.get("approval_id"))
                .and_then(Value::as_str)
                == Some(approval_id)
    })
}

pub fn find_policy_record<'a>(
    detail: &'a Value,
    approval_id: &str,
    decision_id: Option<&str>,
) -> Option<&'a Value> {
    for event in events(detail) {
        if event.get("type").and_then(Value::as_str) != Some("policy.decision") {
            continue;
        }
        let Some(payload) = event.get("payload") else {
            continue;
        };
        let linked = payload.get("approval_id").and_then(Value::as_str) == Some(approval_id);
        let decision = payload.get("decision");
        let same_decision = decision_id.is_some()
            && decision
                .and_then(|item| item.get("decision_id"))
                .and_then(Value::as_str)
                == decision_id;
        if linked || same_decision {
            return Some(event);
        }
    }
    legacy_policy_record(detail, approval_id)
}

fn legacy_policy_record<'a>(detail: &'a Value, approval_id: &str) -> Option<&'a Value> {
    array(detail, "unmapped").iter().find(|record| {
        record.get("source").and_then(Value::as_str) == Some("hutch:policy")
            && record
                .get("raw")
                .and_then(|raw| raw.get("approval_id"))
                .and_then(Value::as_str)
                == Some(approval_id)
    })
}

pub fn find_tool_proposed<'a>(
    detail: &'a Value,
    approval_id: &str,
    request_event: &Value,
) -> Option<&'a Value> {
    let events = events(detail);
    let request_seq = seq(request_event);
    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("tool.proposed") {
            continue;
        }
        let Some(payload) = event.get("payload") else {
            continue;
        };
        if payload.get("approval_id").and_then(Value::as_str) == Some(approval_id) {
            return Some(event);
        }
    }
    let correlated = request_event
        .get("payload")
        .and_then(|payload| payload.get("correlated_tool_call_id"))
        .and_then(Value::as_str);
    if let Some(correlated) = correlated
        && let Some(found) = events.iter().find(|event| {
            event.get("type").and_then(Value::as_str) == Some("tool.proposed")
                && event
                    .get("payload")
                    .and_then(|payload| payload.get("tool_call_id"))
                    .and_then(Value::as_str)
                    == Some(correlated)
        })
    {
        return Some(found);
    }
    let tool = request_event
        .get("payload")
        .and_then(|payload| payload.get("action"))
        .and_then(|action| action.get("tool"))
        .and_then(Value::as_str);
    events
        .iter()
        .filter(|event| {
            event.get("type").and_then(Value::as_str) == Some("tool.proposed")
                && event
                    .get("payload")
                    .and_then(|payload| payload.get("tool_name"))
                    .and_then(Value::as_str)
                    == tool
        })
        .min_by_key(|event| seq(event).abs_diff(request_seq))
}

pub fn find_run_started(detail: &Value) -> Option<&Value> {
    events(detail)
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.started"))
}

pub fn find_state_record<'a>(
    detail: &'a Value,
    approval_id: &str,
    state: &str,
) -> Option<&'a Value> {
    let kind = match state {
        "approved" | "denied" => "approval.decided",
        "expired" => "approval.expired",
        "withdrawn" => "approval.withdrawn",
        _ => return None,
    };
    events(detail).iter().find(|event| {
        event.get("type").and_then(Value::as_str) == Some(kind)
            && event
                .get("payload")
                .and_then(|payload| payload.get("approval_id"))
                .and_then(Value::as_str)
                == Some(approval_id)
    })
}

pub fn seq(record: &Value) -> u32 {
    record.get("run_seq").and_then(Value::as_u64).unwrap_or(0) as u32
}

pub fn trace_ref(record: &Value) -> Value {
    serde_json::json!({
        "run_seq": record.get("run_seq").cloned().unwrap_or(Value::Null),
        "store_seq": record.get("store_seq").cloned().unwrap_or(Value::Null),
        "type": record.get("type").cloned().unwrap_or(Value::Null),
    })
}

pub fn parse_rfc3339_secs(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year = value[0..4].parse::<i64>().ok()?;
    let month = value[5..7].parse::<i64>().ok()?;
    let day = value[8..10].parse::<i64>().ok()?;
    let hour = value[11..13].parse::<i64>().ok()?;
    let minute = value[14..16].parse::<i64>().ok()?;
    let second = value[17..19].parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let mut secs = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    let tail = &value[19..];
    let zone = tail
        .find(['Z', 'z', '+', '-'])
        .map(|index| &tail[index..])
        .unwrap_or("");
    if zone.len() >= 6 && (zone.starts_with('+') || zone.starts_with('-')) {
        let sign = if zone.starts_with('+') { 1 } else { -1 };
        let offset_hours = zone[1..3].parse::<i64>().ok()?;
        let offset_minutes = zone[4..6].parse::<i64>().ok()?;
        secs -= sign * (offset_hours * 3_600 + offset_minutes * 60);
    }
    Some(secs)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
