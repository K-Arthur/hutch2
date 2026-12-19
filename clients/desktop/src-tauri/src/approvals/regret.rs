use std::collections::HashMap;

use serde_json::{Value, json};

use super::records;

const WINDOW_DAYS: i64 = 30;
const WINDOW_SECONDS: i64 = WINDOW_DAYS * 86_400;
const DEFINITION: &str = "Approvals later undone: approved decisions (approve_once or approve_class) in the last 30 days whose recorded undo exists. Today the store's undo signal is revocation of a standing rule created by an approve_class decision (approval.decided.standing_rule_id joined to the standing rule store state revoked). An approve_once execution has no C3 undo record type yet and is not counted. Source: transcript-store approval.decided records plus the S1.6 standing rule store; never prompt count.";

struct Decision {
    decision: String,
    decided_at: String,
    standing_rule_id: Option<String>,
}

pub fn compute(approvals: &[Value], rules: Option<&Value>, now: i64) -> Value {
    let Some(rule_list) = rules.and_then(Value::as_array) else {
        return json!({
            "available": false,
            "reason": "The standing-rule store could not be read, so regret cannot be computed.",
            "window_days": WINDOW_DAYS,
            "definition": DEFINITION,
            "source": "transcript_store:approval.decided + standing_rules:revoked",
        });
    };
    let mut decisions: HashMap<String, Decision> = HashMap::new();
    for approval in approvals {
        collect_decision(approval, &mut decisions);
    }
    let cutoff = now - WINDOW_SECONDS;
    let mut approved = 0u64;
    let mut undone = 0u64;
    for decision in decisions.values() {
        if !matches!(decision.decision.as_str(), "approve_once" | "approve_class") {
            continue;
        }
        let Some(seconds) = records::parse_rfc3339_secs(&decision.decided_at) else {
            continue;
        };
        if seconds < cutoff || seconds > now + 300 {
            continue;
        }
        approved += 1;
        if let Some(rule_id) = &decision.standing_rule_id
            && rule_is_revoked(rule_list, rule_id)
        {
            undone += 1;
        }
    }
    let (rate, label, note) = label_for(approved, undone);
    json!({
        "available": true,
        "window_days": WINDOW_DAYS,
        "definition": DEFINITION,
        "source": "transcript_store:approval.decided + standing_rules:revoked",
        "approved_decisions": approved,
        "undone": undone,
        "rate": rate,
        "label": label,
        "note": note,
    })
}

fn collect_decision(approval: &Value, decisions: &mut HashMap<String, Decision>) {
    let Some(approval_id) = approval.get("id").and_then(Value::as_str) else {
        return;
    };
    let decision = records::text_or(approval, "decision");
    if decision.is_empty() {
        return;
    }
    let decided_at = records::text_or(approval, "decided_at");
    if decided_at.is_empty() {
        return;
    }
    decisions.insert(
        approval_id.to_string(),
        Decision {
            decision,
            decided_at,
            standing_rule_id: records::text(approval, "standing_rule_id"),
        },
    );
}

fn rule_is_revoked(rules: &[Value], rule_id: &str) -> bool {
    rules.iter().any(|rule| {
        rule.get("id").and_then(Value::as_str) == Some(rule_id)
            && (rule.get("state").and_then(Value::as_str) == Some("revoked")
                || rule
                    .get("revoked_at")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty()))
    })
}

fn label_for(approved: u64, undone: u64) -> (Value, String, Value) {
    if approved == 0 {
        return (
            Value::Null,
            "No approved decisions in the last 30 days — no regret rate yet".to_string(),
            Value::Null,
        );
    }
    let rate = undone as f64 / approved as f64;
    let percent = rate * 100.0;
    let text = if undone == 0 {
        "0%".to_string()
    } else if (percent.fract()).abs() < 0.05 {
        format!("{percent:.0}%")
    } else {
        format!("{percent:.1}%")
    };
    let note = if undone == 0 {
        json!("no undo records yet")
    } else {
        Value::Null
    };
    (
        json!(rate),
        format!("{undone} of {approved} approved decisions later undone ({text})"),
        note,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn regret_reads_decisions_from_the_approval_list_records() {
        let now = records::parse_rfc3339_secs("2026-12-18T12:00:00Z").expect("time");
        let approvals = vec![
            json!({
                "id": "a1",
                "state": "approved",
                "decision": "approve_class",
                "decided_at": "2026-12-17T10:00:00Z",
                "standing_rule_id": "rule-1"
            }),
            json!({
                "id": "a2",
                "state": "approved",
                "decision": "approve_once",
                "decided_at": "2026-12-17T11:00:00Z",
                "standing_rule_id": null
            }),
            json!({
                "id": "a3",
                "state": "expired",
                "decision": null,
                "decided_at": null,
                "standing_rule_id": null
            }),
        ];
        let rules = json!([{ "id": "rule-1", "state": "revoked" }]);
        let regret = compute(&approvals, Some(&rules), now);
        assert_eq!(regret["available"], true);
        assert_eq!(regret["approved_decisions"], 2);
        assert_eq!(regret["undone"], 1);
        assert!(regret["label"].as_str().unwrap().contains("1 of 2"));
    }
}
