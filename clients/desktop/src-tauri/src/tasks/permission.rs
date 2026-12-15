use std::path::Path;

use serde_json::{Value, json};

pub fn posture(app_data: &Path, bot_id: &str) -> Value {
    let policy = std::fs::read_to_string(app_data.join("policy").join("policy.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let profile_id = policy
        .as_ref()
        .and_then(|value| value.get("profile_by_bot"))
        .and_then(|map| map.get(bot_id))
        .and_then(Value::as_str)
        .map(str::to_string);
    let Some(profile_id) = profile_id else {
        return json!({
            "assigned": false,
            "profile_id": null,
            "lines": ["No permission profile is assigned; policy checks each action and asks you when it is consequential."],
            "tiers": null,
        });
    };
    let profile_path = app_data
        .join("policy")
        .join("profiles")
        .join(format!("{profile_id}.json"));
    let profile = std::fs::read_to_string(&profile_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let Some(profile) = profile else {
        return json!({
            "assigned": true,
            "profile_id": profile_id,
            "lines": [format!("The permission profile {profile_id} could not be read from disk.")],
            "tiers": null,
        });
    };
    let tiers = profile.get("tiers").cloned().unwrap_or(Value::Null);
    let lines = tier_lines(&tiers);
    json!({
        "assigned": true,
        "profile_id": profile_id,
        "lines": lines,
        "tiers": tiers,
        "source": profile.get("source").cloned().unwrap_or(Value::Null),
        "approved_at": profile.get("approved_at").cloned().unwrap_or(Value::Null),
    })
}

fn tier_lines(tiers: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let labels = [
        ("reads_freely", "Reads freely"),
        ("writes_with_approval", "Writes need your approval"),
        ("always_parked", "Always asks you first"),
        ("never_allowed", "Never allowed"),
    ];
    for (key, label) in labels {
        let classes = tiers
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if classes.is_empty() {
            continue;
        }
        let words: Vec<String> = classes
            .iter()
            .filter_map(Value::as_str)
            .map(class_phrase)
            .collect();
        lines.push(format!("{label}: {}.", words.join(", ")));
    }
    if lines.is_empty() {
        lines.push("The permission profile lists no tiers; policy judges each action.".to_string());
    }
    lines
}

pub fn class_phrase(class: &str) -> String {
    match class {
        "read" => "reading files".to_string(),
        "write" => "writing files".to_string(),
        "send" => "sending messages".to_string(),
        "network" => "using the network".to_string(),
        "execute" => "running commands".to_string(),
        "install" => "installing software".to_string(),
        "configure" => "changing settings".to_string(),
        "pay" => "making payments".to_string(),
        "sign" => "signing".to_string(),
        "delete" => "deleting files".to_string(),
        other => format!("{other} actions"),
    }
}

fn class_verb(class: &str) -> String {
    match class {
        "read" => "read files".to_string(),
        "write" => "write files".to_string(),
        "send" => "send messages".to_string(),
        "network" => "use the network".to_string(),
        "execute" => "run commands".to_string(),
        "install" => "install software".to_string(),
        "configure" => "change settings".to_string(),
        "pay" => "make payments".to_string(),
        "sign" => "sign".to_string(),
        "delete" => "delete files".to_string(),
        other => format!("do {other} actions"),
    }
}

pub fn standing_rule_sentence(rule: &Value, uses: u32) -> String {
    let class = rule
        .get("action_class")
        .and_then(Value::as_str)
        .unwrap_or("other");
    let scope = rule.get("scope").cloned().unwrap_or(Value::Null);
    let scope_kind = scope.get("kind").and_then(Value::as_str).unwrap_or("");
    let scope_value = scope.get("value").and_then(Value::as_str).unwrap_or("");
    let max_uses = rule.get("max_uses").and_then(Value::as_u64).unwrap_or(0);
    let recorded_uses = rule.get("uses_used").and_then(Value::as_u64).unwrap_or(0);
    let uses = u64::from(uses).max(recorded_uses);
    let expires = rule
        .get("expires_at")
        .and_then(Value::as_str)
        .map(super::schedule::short_date)
        .unwrap_or_else(|| "an unrecorded date".to_string());
    let scope_text = scope_phrase(scope_kind, scope_value, class);
    let plural = if max_uses == 1 { "" } else { "s" };
    let mut sentence = format!(
        "A standing rule allowed this run to {}{scope_text} without asking again: you allowed it for up to {max_uses} use{plural}, until {expires} (used {uses} of {max_uses} so far).",
        class_verb(class)
    );
    if let Some(state) = rule.get("state").and_then(Value::as_str) {
        match state {
            "revoked" => sentence.push_str(
                " The rule has since been revoked; it still allowed the action when this run asked.",
            ),
            "expired" => sentence.push_str(
                " The rule has since expired; it still allowed the action when this run asked.",
            ),
            "exhausted" => sentence.push_str(
                " The rule has since used all its uses; it still allowed the action when this run asked.",
            ),
            _ => {}
        }
    }
    sentence
}

fn scope_phrase(kind: &str, value: &str, class: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    match kind {
        "action_class" => {
            if value == class {
                String::new()
            } else {
                format!(" only for {value} actions")
            }
        }
        "path" => format!(" only in {value}"),
        "domain" => format!(" only on {value}"),
        "sender" => format!(" only with {value}"),
        "app" => format!(" only in {value}"),
        "bot" => format!(" only for bot {value}"),
        _ => format!(" only within {value}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_rule_sentence_avoids_ids_and_codes() {
        let rule = json!({
            "id": "rule-secret-1",
            "action_class": "execute",
            "scope": {"kind": "action_class", "value": "execute"},
            "max_uses": 100,
            "uses_used": 1,
            "expires_at": "2027-01-01T00:00:00Z",
            "state": "active",
        });
        let text = standing_rule_sentence(&rule, 1);
        assert!(text.contains("run commands"));
        assert!(text.contains("100 uses"));
        assert!(text.contains("1 Jan 2027"));
        assert!(!text.contains("rule-secret-1"));
        assert!(!text.contains("allowed_by_standing_rule"));
    }
}
