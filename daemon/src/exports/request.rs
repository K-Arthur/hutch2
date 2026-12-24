use crate::json::Json;

use super::model::{ExportError, ExportFormat, ExportRequest, SessionInfo};

const MAX_RUN_IDS: usize = 200;
const MAX_RUN_ID_BYTES: usize = 128;
const MAX_SESSION_ID_BYTES: usize = 256;
const MAX_TITLE_BYTES: usize = 512;
const MAX_ASSISTANT_BYTES: usize = 256;
const SESSION_KINDS: &[&str] = &["main", "chat", "job", "task"];

pub fn parse_request(body: &Json) -> Result<ExportRequest, ExportError> {
    let Some(entries) = body.as_object() else {
        return Err(ExportError::invalid_request(
            "the request body must be an object",
        ));
    };
    reject_unknown(
        entries,
        &["format", "run_ids", "session", "allow_live_private"],
        "invalid_request",
    )?;
    let format = parse_format(body.get("format"))?;
    let run_ids = parse_run_ids(body.get("run_ids"))?;
    let session = match body.get("session") {
        Some(value) if !matches!(value, Json::Null) => parse_session(value)?,
        _ => SessionInfo::default(),
    };
    let allow_live_private = match body.get("allow_live_private") {
        Some(Json::Bool(value)) => *value,
        Some(Json::Null) | None => false,
        Some(_) => {
            return Err(ExportError::invalid_request(
                "allow_live_private must be a boolean",
            ));
        }
    };
    Ok(ExportRequest {
        format,
        run_ids,
        session,
        allow_live_private,
    })
}

pub fn parse_query_request(
    format: Option<&str>,
    run_id: &str,
) -> Result<ExportRequest, ExportError> {
    let format = match format {
        Some(value) => ExportFormat::parse(value).ok_or_else(ExportError::invalid_format)?,
        None => ExportFormat::Markdown,
    };
    if validate_run_id(run_id).is_err() {
        return Err(ExportError::invalid_run_id(
            "the run id has an invalid shape",
        ));
    }
    Ok(ExportRequest {
        format,
        run_ids: vec![run_id.to_string()],
        session: SessionInfo::default(),
        allow_live_private: false,
    })
}

fn parse_format(value: Option<&Json>) -> Result<ExportFormat, ExportError> {
    value
        .and_then(Json::as_str)
        .and_then(ExportFormat::parse)
        .ok_or_else(ExportError::invalid_format)
}

fn parse_run_ids(value: Option<&Json>) -> Result<Vec<String>, ExportError> {
    let Some(items) = value.and_then(Json::as_array) else {
        return Err(ExportError::run_ids_required());
    };
    if items.is_empty() {
        return Err(ExportError::run_ids_required());
    }
    if items.len() > MAX_RUN_IDS {
        return Err(ExportError::too_many_runs());
    }
    let mut run_ids = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ExportError::invalid_run_id("each run id must be a string"));
        };
        validate_run_id(text)?;
        if run_ids.iter().any(|existing| existing == text) {
            return Err(ExportError::invalid_run_id(format!(
                "run id {text} appears more than once"
            )));
        }
        run_ids.push(text.to_string());
    }
    Ok(run_ids)
}

fn validate_run_id(text: &str) -> Result<(), ExportError> {
    let valid_shape = !text.is_empty()
        && text.len() <= MAX_RUN_ID_BYTES
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'));
    if valid_shape {
        Ok(())
    } else {
        Err(ExportError::invalid_run_id(
            "run ids are 1..=128 characters of letters, digits, '.', '_', ':' or '-'",
        ))
    }
}

fn parse_session(value: &Json) -> Result<SessionInfo, ExportError> {
    let Some(entries) = value.as_object() else {
        return Err(ExportError::invalid_session("session must be an object"));
    };
    reject_unknown(
        entries,
        &["id", "title", "kind", "assistant_id", "assistant_name"],
        "invalid_session",
    )?;
    let mut session = SessionInfo::default();
    if let Some(item) = value.get("id") {
        session.id = session_text(item, "id", MAX_SESSION_ID_BYTES)?;
        if session.id.is_empty() {
            session.id = "session".to_string();
        }
    }
    if let Some(item) = value.get("title") {
        session.title = session_text(item, "title", MAX_TITLE_BYTES)?;
        if session.title.trim().is_empty() {
            session.title = "Untitled session".to_string();
        }
    }
    if let Some(item) = value.get("kind") {
        let kind = session_text(item, "kind", 16)?;
        if !SESSION_KINDS.contains(&kind.as_str()) {
            return Err(ExportError::invalid_session(
                "kind must be main, chat, job or task",
            ));
        }
        session.kind = kind;
    }
    if let Some(item) = value.get("assistant_id") {
        session.assistant_id = session_text(item, "assistant_id", MAX_ASSISTANT_BYTES)?;
        if session.assistant_id.is_empty() {
            session.assistant_id = "default".to_string();
        }
    }
    if let Some(item) = value.get("assistant_name") {
        session.assistant_name = session_text(item, "assistant_name", MAX_ASSISTANT_BYTES)?;
    }
    Ok(session)
}

fn session_text(value: &Json, field: &str, max_bytes: usize) -> Result<String, ExportError> {
    let Some(text) = value.as_str() else {
        return Err(ExportError::invalid_session(format!(
            "session.{field} must be a string"
        )));
    };
    if text.len() > max_bytes {
        return Err(ExportError::invalid_session(format!(
            "session.{field} is longer than {max_bytes} bytes"
        )));
    }
    if text
        .chars()
        .any(|character| character.is_control() && character != ' ')
    {
        return Err(ExportError::invalid_session(format!(
            "session.{field} contains a control character"
        )));
    }
    Ok(text.to_string())
}

fn reject_unknown(
    entries: &[(String, Json)],
    allowed: &[&str],
    code: &'static str,
) -> Result<(), ExportError> {
    for (name, _) in entries {
        if !allowed.contains(&name.as_str()) {
            return Err(ExportError::new(code, format!("unknown field {name}"), 400));
        }
    }
    Ok(())
}
