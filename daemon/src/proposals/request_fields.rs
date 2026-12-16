use crate::json::Json;

use super::error::ProposalError;
use super::request::{Demonstration, FIELDS, FileInput};

pub(super) fn parse_files(value: &Json) -> Result<Vec<FileInput>, ProposalError> {
    let Some(items) = value.get("files") else {
        return Ok(Vec::new());
    };
    let array = items
        .as_array()
        .ok_or_else(|| invalid("files must be an array"))?;
    array
        .iter()
        .map(|item| {
            if let Some(object) = item.as_object() {
                for (key, _) in object {
                    if !matches!(key.as_str(), "path" | "content") {
                        return Err(invalid(format!("unknown file field {key}")));
                    }
                }
            }
            Ok(FileInput {
                path: required_text(item, "path")?,
                content: required_text_allow_empty(item, "content")?,
            })
        })
        .collect()
}

pub(super) fn parse_demonstration(value: &Json) -> Result<Option<Demonstration>, ProposalError> {
    let Some(demo) = value.get("demonstration") else {
        return Ok(None);
    };
    if let Some(object) = demo.as_object() {
        for (key, _) in object {
            if !matches!(key.as_str(), "name" | "description" | "steps") {
                return Err(invalid(format!("unknown demonstration field {key}")));
            }
        }
    }
    let name = required_text(demo, "name")?;
    let description = optional_text(demo, "description")?;
    let steps = demo
        .get("steps")
        .and_then(Json::as_array)
        .ok_or_else(|| invalid("demonstration.steps must be an array"))?
        .iter()
        .map(|step| {
            step.as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .ok_or_else(|| invalid("demonstration steps must be non-empty strings"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if steps.is_empty() || steps.len() > 100 {
        return Err(invalid("demonstration needs 1 to 100 steps"));
    }
    Ok(Some(Demonstration {
        name,
        description,
        steps,
    }))
}

pub(super) fn reject_unknown(object: &[(String, Json)]) -> Result<(), ProposalError> {
    for (key, _) in object {
        if !FIELDS.contains(&key.as_str()) {
            return Err(invalid(format!("unknown proposal field {key}")));
        }
    }
    Ok(())
}

pub(super) fn reject_present(value: &Json, names: &[&str]) -> Result<(), ProposalError> {
    for name in names {
        if value.get(name).is_some() {
            return Err(invalid(format!("field {name} is not valid for this kind")));
        }
    }
    Ok(())
}

pub(super) fn required_text(value: &Json, key: &str) -> Result<String, ProposalError> {
    let text = required_text_allow_empty(value, key)?;
    if text.trim().is_empty() {
        return Err(invalid(format!("{key} must not be empty")));
    }
    Ok(text.trim().to_string())
}

pub(super) fn required_text_allow_empty(value: &Json, key: &str) -> Result<String, ProposalError> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| invalid(format!("{key} is required and must be a string")))
}

pub(super) fn optional_text(value: &Json, key: &str) -> Result<Option<String>, ProposalError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.trim().to_string()).filter(|v| !v.is_empty())),
        Some(_) => Err(invalid(format!("{key} must be a string"))),
    }
}

pub(super) fn optional_raw_text(value: &Json, key: &str) -> Result<Option<String>, ProposalError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(format!("{key} must be a string"))),
    }
}

pub(super) fn optional_bool(value: &Json, key: &str) -> Result<Option<bool>, ProposalError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(invalid(format!("{key} must be a boolean"))),
    }
}

pub(super) fn invalid(message: impl Into<String>) -> ProposalError {
    ProposalError::new("invalid_proposal", message)
}
