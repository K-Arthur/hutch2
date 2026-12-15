use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{Value, json};

use crate::channel::DaemonClient;

use super::permission;
use super::records::{self, task_state};
use super::schedule;

const RULES_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);

pub(super) fn build(
    origin: &str,
    bot_id: &str,
    details: &[Value],
    app_data: &Path,
    client: Option<&DaemonClient>,
    bots: &BTreeMap<String, Value>,
) -> Value {
    let refs: Vec<&Value> = details.iter().collect();
    let (state, word) = task_state(&refs);
    let schedule = schedule_json(details);
    let trigger = details
        .iter()
        .rev()
        .find_map(records::trigger_record)
        .cloned()
        .map(|raw| json!({ "raw": raw }));
    let bot = bots.get(bot_id).cloned().unwrap_or(Value::Null);
    let posture = permission::posture(app_data, bot_id);
    let standing_rules = standing_rules(details, client, app_data);
    let run_ids: Vec<Value> = details
        .iter()
        .filter_map(|detail| detail.get("run")?.get("id")?.as_str())
        .map(|id| json!(id))
        .collect();
    let bot_lines = bot_lines(bot_id, &bot);
    json!({
        "origin": origin,
        "state": state,
        "state_word": word,
        "scheduled": !schedule.is_null(),
        "schedule": schedule,
        "trigger": trigger,
        "bot": bot,
        "bot_lines": bot_lines,
        "posture": posture,
        "standing_rules": standing_rules,
        "run_ids": run_ids,
        "runs": details,
    })
}

fn schedule_json(details: &[Value]) -> Value {
    let Some(raw) = details.iter().rev().find_map(records::schedule_record) else {
        return Value::Null;
    };
    let schedule = raw.get("schedule").cloned().unwrap_or(Value::Null);
    let expression = schedule
        .get("expression")
        .and_then(Value::as_str)
        .unwrap_or("");
    let timezone = schedule
        .get("timezone")
        .and_then(Value::as_str)
        .unwrap_or("");
    let local = raw.get("scheduled_for_local").and_then(Value::as_str);
    json!({
        "kind": schedule.get("kind").cloned().unwrap_or(Value::Null),
        "expression": expression,
        "timezone": timezone,
        "scheduled_for": raw.get("scheduled_for").cloned().unwrap_or(Value::Null),
        "scheduled_for_local": local,
        "skipped_occurrences": raw.get("skipped_occurrences").cloned().unwrap_or(Value::Null),
        "sentence": schedule::sentence(expression, timezone, local),
        "raw": raw,
    })
}

fn bot_lines(bot_id: &str, bot: &Value) -> Vec<String> {
    let name = bot
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(bot_id);
    let tools: Vec<String> = bot
        .get("tools")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if tools.is_empty() {
        vec![
            format!("Runs as {name}."),
            format!("No tools are listed for {name}."),
        ]
    } else {
        vec![format!("Runs as {name}, with tools: {}.", tools.join(", "))]
    }
}

struct RuleUse {
    rule_id: String,
    decision_id: String,
    run_id: String,
    sequence: Option<u64>,
    uses: u32,
}

fn standing_rules(details: &[Value], client: Option<&DaemonClient>, app_data: &Path) -> Vec<Value> {
    let mut uses: HashMap<String, Vec<(String, Option<u64>)>> = HashMap::new();
    let mut seen: Vec<(String, String, String)> = Vec::new();
    let mut entries: Vec<RuleUse> = Vec::new();
    for detail in details {
        collect_rule_uses(detail, &mut entries, &mut uses, &mut seen);
    }
    let rules = current_rules(client);
    let mut result = Vec::new();
    for entry in entries {
        let rule = rules
            .get(&entry.rule_id)
            .cloned()
            .or_else(|| transcript_rule(app_data, &entry.rule_id))
            .unwrap_or_else(|| json!({ "id": entry.rule_id }));
        let mut records: Vec<Value> = entry.sequence.into_iter().map(|seq| json!(seq)).collect();
        if let Some(list) = uses.get(&entry.rule_id) {
            for (_, seq) in list {
                if let Some(seq) = seq
                    && !records.iter().any(|item| item.as_u64() == Some(*seq))
                {
                    records.push(json!(seq));
                }
            }
        }
        let sentence = permission::standing_rule_sentence(&rule, entry.uses);
        result.push(json!({
            "rule_id": entry.rule_id,
            "decision_id": entry.decision_id,
            "run_id": entry.run_id,
            "sentence": sentence,
            "rule": rule,
            "records": records,
        }));
    }
    result
}

fn collect_rule_uses(
    detail: &Value,
    entries: &mut Vec<RuleUse>,
    uses: &mut HashMap<String, Vec<(String, Option<u64>)>>,
    seen: &mut Vec<(String, String, String)>,
) {
    let run_id = detail
        .get("run")
        .and_then(|run| run.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if let Some(events) = detail.get("events").and_then(Value::as_array) {
        for event in events {
            let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "policy.decision"
                && let Some(decision) = event.get("payload").and_then(|p| p.get("decision"))
            {
                record_decision(decision, event, &run_id, entries, seen);
            }
            if kind == "standing_rule" {
                let payload = event.get("payload").cloned().unwrap_or(Value::Null);
                if payload.get("event").and_then(Value::as_str) == Some("used") {
                    let rule_id = payload
                        .get("rule_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let decision_id = payload
                        .get("decision_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let seq = event.get("store_seq").and_then(Value::as_u64);
                    uses.entry(rule_id).or_default().push((decision_id, seq));
                }
            }
        }
    }
    if let Some(records) = detail.get("unmapped").and_then(Value::as_array) {
        for record in records {
            if record.get("source").and_then(Value::as_str) != Some("hutch:policy") {
                continue;
            }
            if let Some(decision) = record.get("raw").and_then(|raw| raw.get("decision")) {
                record_decision(decision, record, &run_id, entries, seen);
            }
        }
    }
}

fn record_decision(
    decision: &Value,
    record: &Value,
    run_id: &str,
    entries: &mut Vec<RuleUse>,
    seen: &mut Vec<(String, String, String)>,
) {
    let decision_word = decision
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reason = decision
        .get("reason_code")
        .and_then(Value::as_str)
        .unwrap_or("");
    let matched = decision.get("matched_rule").cloned().unwrap_or(Value::Null);
    let matched_kind = matched.get("kind").and_then(Value::as_str).unwrap_or("");
    if decision_word != "allow" {
        return;
    }
    if reason != "allowed_by_standing_rule" && matched_kind != "standing_rule" {
        return;
    }
    let Some(rule_id) = matched.get("id").and_then(Value::as_str) else {
        return;
    };
    let decision_id = decision
        .get("decision_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let key = (run_id.to_string(), decision_id.clone(), rule_id.to_string());
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    let sequence = record
        .get("store_seq")
        .or_else(|| record.get("seq"))
        .and_then(Value::as_u64);
    let uses = entries
        .iter()
        .filter(|entry| entry.rule_id == rule_id)
        .count() as u32
        + 1;
    entries.push(RuleUse {
        rule_id: rule_id.to_string(),
        decision_id,
        run_id: run_id.to_string(),
        sequence,
        uses,
    });
}

fn current_rules(client: Option<&DaemonClient>) -> HashMap<String, Value> {
    let mut map = HashMap::new();
    let Some(client) = client else {
        return map;
    };
    let Ok(value) = client.get("/v1/standing-rules", RULES_TIMEOUT) else {
        return map;
    };
    let Some(items) = value.as_array() else {
        return map;
    };
    for item in items {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            map.insert(id.to_string(), item.clone());
        }
    }
    map
}

fn transcript_rule(app_data: &Path, rule_id: &str) -> Option<Value> {
    let text = std::fs::read_to_string(app_data.join("transcript").join("events.jsonl")).ok()?;
    let mut found: Option<Value> = None;
    for line in text.lines() {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if record.get("type").and_then(Value::as_str) != Some("standing_rule") {
            continue;
        }
        let Some(payload) = record.get("payload") else {
            continue;
        };
        if payload.get("rule_id").and_then(Value::as_str) != Some(rule_id) {
            continue;
        }
        match payload.get("event").and_then(Value::as_str) {
            Some("created") => {
                found = Some(json!({
                    "id": rule_id,
                    "action_class": payload.get("action_class").cloned().unwrap_or(Value::Null),
                    "scope": payload.get("scope").cloned().unwrap_or(Value::Null),
                    "expires_at": payload.get("expires_at").cloned().unwrap_or(Value::Null),
                    "max_uses": payload.get("max_uses").cloned().unwrap_or(Value::Null),
                    "uses_used": 0,
                    "state": "active",
                }));
            }
            Some("revoked") => {
                if let Some(rule) = found.as_mut().and_then(Value::as_object_mut) {
                    rule.insert("state".to_string(), json!("revoked"));
                }
            }
            _ => {}
        }
    }
    found
}
