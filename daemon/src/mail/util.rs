//! Small validation and JSON helpers shared by the mail routes and providers.

use crate::json::Json;

use super::types::MailError;

pub const MAX_RECIPIENTS: usize = 50;
pub const MAX_SUBJECT_BYTES: usize = 900;
pub const MAX_BODY_BYTES: usize = 512 * 1024;
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_ATTACHMENTS: usize = 10;
pub const MAX_ATTACHMENT_TOTAL: usize = 20 * 1024 * 1024;

pub fn url_encode(value: &str) -> String {
    crate::mail::encoding::url_encode(value)
}

pub fn reject_unknown(body: &Json, allowed: &[&str], context: &str) -> Result<(), MailError> {
    let object = body
        .as_object()
        .ok_or_else(|| MailError::bad_request(format!("{context} must be a JSON object")))?;
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(MailError::bad_request(format!(
                "{context} has unknown field {key}"
            )));
        }
    }
    Ok(())
}

pub fn required_text(body: &Json, key: &str, context: &str) -> Result<String, MailError> {
    optional_text(body, key, context)?
        .ok_or_else(|| MailError::bad_request(format!("{key} is required in {context}")))
}

pub fn optional_text(body: &Json, key: &str, context: &str) -> Result<Option<String>, MailError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(MailError::bad_request(format!(
            "{key} in {context} must be a string"
        ))),
    }
}

pub fn optional_bool(body: &Json, key: &str, context: &str) -> Result<Option<bool>, MailError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(MailError::bad_request(format!(
            "{key} in {context} must be true or false"
        ))),
    }
}

pub fn optional_u16(
    body: &Json,
    key: &str,
    default: Option<u16>,
) -> Result<Option<u16>, MailError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(value) => {
            let number = value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
                .ok_or_else(|| MailError::bad_request(format!("{key} must be a port number")))?;
            u16::try_from(number)
                .map(Some)
                .map_err(|_| MailError::bad_request(format!("{key} is out of range")))
        }
    }
}

/// A single address or `Name <address>`; normalized address returned separately.
pub fn parse_address(raw: &str) -> Result<(String, String), MailError> {
    let text = raw.trim();
    if text.is_empty() || text.len() > 320 || text.chars().any(|ch| ch.is_control()) {
        return Err(MailError::bad_request("an email address is malformed"));
    }
    let (name, address) = match (text.find('<'), text.rfind('>')) {
        (Some(start), Some(end)) if end > start => {
            let name = text[..start].trim().trim_matches('"').trim().to_string();
            let address = text[start + 1..end].trim().to_string();
            (name, address)
        }
        (None, None) => (String::new(), text.to_string()),
        _ => return Err(MailError::bad_request("an email address is malformed")),
    };
    let normalized = normalize_email(&address)?;
    Ok((name, normalized))
}

pub fn normalize_email(address: &str) -> Result<String, MailError> {
    let address = address.trim();
    if address.len() > 254 || address.contains('\r') || address.contains('\n') {
        return Err(MailError::bad_request("an email address is malformed"));
    }
    let Some((local, domain)) = address.rsplit_once('@') else {
        return Err(MailError::bad_request("an email address needs @"));
    };
    let valid_local = !local.is_empty()
        && local.len() <= 64
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~.".contains(ch));
    let valid_domain = !domain.is_empty()
        && domain.len() <= 253
        && domain.contains('.')
        && domain.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        });
    if !valid_local || !valid_domain {
        return Err(MailError::bad_request(format!(
            "email address {address} is not valid"
        )));
    }
    Ok(address.to_ascii_lowercase())
}

pub fn recipient_list(body: &Json, key: &str, required: bool) -> Result<Vec<String>, MailError> {
    let items = match body.get(key) {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| MailError::bad_request(format!("{key} items must be strings")))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(Json::String(text)) => vec![text.clone()],
        Some(_) => {
            return Err(MailError::bad_request(format!(
                "{key} must be an array of addresses"
            )));
        }
    };
    if items.len() > MAX_RECIPIENTS {
        return Err(MailError::bad_request(format!(
            "{key} has more than {MAX_RECIPIENTS} recipients"
        )));
    }
    let mut out = Vec::new();
    for item in items {
        let (_, address) = parse_address(&item)?;
        if !out.contains(&address) {
            out.push(address);
        }
    }
    if required && out.is_empty() {
        return Err(MailError::bad_request(format!(
            "{key} must contain at least one address"
        )));
    }
    Ok(out)
}

pub fn validate_header_text(value: &str, field: &str, max: usize) -> Result<String, MailError> {
    if value.len() > max || value.chars().any(|ch| matches!(ch, '\r' | '\n' | '\0')) {
        return Err(MailError::bad_request(format!(
            "{field} contains an invalid header character or is too long"
        )));
    }
    Ok(value.to_string())
}

pub fn validate_message_id(value: &str) -> Result<String, MailError> {
    let trimmed = value.trim().trim_start_matches('<').trim_end_matches('>');
    if trimmed.is_empty()
        || trimmed.len() > 320
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '<')
    {
        return Err(MailError::bad_request("message id header is malformed"));
    }
    Ok(trimmed.to_string())
}

pub fn str_field<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

pub fn opt_str(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

pub fn arr_strings(value: &Json, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn str_array(items: &[String]) -> Json {
    Json::Array(items.iter().map(Json::string).collect())
}

/// Strip characters that would break a header or MIME parameter.
pub fn sanitize_token(value: &str, fallback: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n' | '\0' | '"' | '\\' | '/'))
        .take(120)
        .collect();
    if cleaned.trim().is_empty() {
        fallback.to_string()
    } else {
        cleaned.trim().to_string()
    }
}

pub fn json_strings(values: &[String]) -> Json {
    Json::Array(values.iter().map(Json::string).collect())
}
