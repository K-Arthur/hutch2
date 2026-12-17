use serde_json::Value;

pub fn channel_record(detail: &Value) -> Option<&Value> {
    detail
        .get("unmapped")?
        .as_array()?
        .iter()
        .find(|record| {
            record.get("source").and_then(Value::as_str) == Some("hutch:channel")
                && record.get("reason").and_then(Value::as_str) == Some("channel message")
        })?
        .get("raw")
}

pub fn channel_label(channel: &str) -> String {
    match channel {
        "telegram" => "Telegram".to_string(),
        "email" => "Email".to_string(),
        "schedule" => "Schedule".to_string(),
        "trigger" => "Trigger".to_string(),
        "" => "Channel".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}
