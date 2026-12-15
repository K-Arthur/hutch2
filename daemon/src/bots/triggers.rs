use crate::json::Json;

use super::config::reject_unknown;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventTrigger {
    Email { subject_contains: Option<String> },
    Webhook { path: String },
    File { path: String },
    Url { url: String },
}

impl EventTrigger {
    pub fn parse(value: &Json) -> Result<Self, String> {
        let object = value
            .as_object()
            .ok_or_else(|| "trigger must be an object".to_string())?;
        match value.get("kind").and_then(Json::as_str) {
            Some("email") => parse_email(object, value),
            Some("webhook") => parse_webhook(object, value),
            Some("file") => parse_file(object, value),
            Some("url") => parse_url(object, value),
            Some(other) => Err(format!("unknown trigger kind {other}")),
            None => Err("trigger.kind must be email, webhook, file or url".to_string()),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Email { subject_contains } => match subject_contains {
                Some(value) if value.trim().is_empty() => {
                    Err("trigger email subject_contains must not be empty".to_string())
                }
                _ => Ok(()),
            },
            Self::Webhook { path } => {
                if path.trim().is_empty() {
                    Err("trigger webhook path must not be empty".to_string())
                } else {
                    Ok(())
                }
            }
            Self::File { path } => {
                if path.trim().is_empty() {
                    Err("trigger file path must not be empty".to_string())
                } else {
                    Ok(())
                }
            }
            Self::Url { url } => {
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    Err("trigger url must start with http:// or https://".to_string())
                } else {
                    Ok(())
                }
            }
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Email { .. } => "email",
            Self::Webhook { .. } => "webhook",
            Self::File { .. } => "file",
            Self::Url { .. } => "url",
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            Self::Email { subject_contains } => Json::object(vec![
                ("kind", Json::string("email")),
                ("subject_contains", Json::from(subject_contains.clone())),
            ]),
            Self::Webhook { path } => Json::object(vec![
                ("kind", Json::string("webhook")),
                ("path", Json::string(path)),
            ]),
            Self::File { path } => Json::object(vec![
                ("kind", Json::string("file")),
                ("path", Json::string(path)),
            ]),
            Self::Url { url } => Json::object(vec![
                ("kind", Json::string("url")),
                ("url", Json::string(url)),
            ]),
        }
    }
}

pub fn parse_list(value: Option<&Json>) -> Result<Vec<EventTrigger>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| "bot config: triggers must be an array".to_string())?;
    items.iter().map(EventTrigger::parse).collect()
}

pub fn list_json(triggers: &[EventTrigger]) -> Json {
    Json::Array(triggers.iter().map(EventTrigger::to_json).collect())
}

fn parse_email(object: &[(String, Json)], value: &Json) -> Result<EventTrigger, String> {
    reject_unknown(object, &["kind", "subject_contains"])?;
    let subject_contains = match value.get("subject_contains") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        Some(Json::String(_)) => {
            return Err("trigger email subject_contains must not be empty".to_string());
        }
        Some(_) => return Err("trigger email subject_contains must be a string".to_string()),
    };
    Ok(EventTrigger::Email { subject_contains })
}

fn parse_webhook(object: &[(String, Json)], value: &Json) -> Result<EventTrigger, String> {
    reject_unknown(object, &["kind", "path"])?;
    Ok(EventTrigger::Webhook {
        path: required_text(value, "path", "webhook")?,
    })
}

fn parse_file(object: &[(String, Json)], value: &Json) -> Result<EventTrigger, String> {
    reject_unknown(object, &["kind", "path"])?;
    Ok(EventTrigger::File {
        path: required_text(value, "path", "file")?,
    })
}

fn parse_url(object: &[(String, Json)], value: &Json) -> Result<EventTrigger, String> {
    reject_unknown(object, &["kind", "url"])?;
    let trigger = EventTrigger::Url {
        url: required_text(value, "url", "url")?,
    };
    trigger.validate()?;
    Ok(trigger)
}

fn required_text(value: &Json, key: &str, kind: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("trigger {kind} {key} must be a non-empty string"))
}
