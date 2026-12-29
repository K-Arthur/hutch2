//! Body helpers shared by the conversation routes: only the named fields are
//! allowed, and string fields are text or null.

use crate::conversations::ConversationError;
use crate::json::Json;

pub(super) fn reject_unknown(body: &Json, allowed: &[&str]) -> Result<(), ConversationError> {
    let object = body
        .as_object()
        .ok_or_else(|| ConversationError::new(400, "invalid_body", "the body must be an object"))?;
    crate::bots::config::reject_unknown(object, allowed)
        .map_err(|message| ConversationError::new(400, "invalid_field", message))
}

pub(super) fn text(body: &Json, key: &str) -> Result<Option<String>, ConversationError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(ConversationError::new(
            400,
            "invalid_field",
            format!("{key} must be a string"),
        )),
    }
}
