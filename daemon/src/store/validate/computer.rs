//! Optional computer approval fields on `approval.requested`.

use crate::json::Json;

use super::{require, require_integer, require_object, require_string};

pub(super) fn validate_approval_computer(payload: &Json, context: &str) -> Result<(), String> {
    if let Some(kind) = payload.get("kind")
        && kind.as_str() != Some("computer")
    {
        return Err(format!("{context}: kind must be computer when present"));
    }
    let Some(computer) = payload
        .get("computer")
        .filter(|value| !matches!(value, Json::Null))
    else {
        return Ok(());
    };
    require_object(computer, "computer")?;
    for field in ["sentence", "class", "actor", "intent"] {
        require_string(computer, field, "computer")?;
    }
    let target = require(computer, "target", "computer")?;
    require_object(target, "computer.target")?;
    for field in ["role", "name", "url"] {
        require_string(target, field, "computer.target")?;
    }
    if let Some(screenshot) = computer
        .get("screenshot")
        .filter(|value| !matches!(value, Json::Null))
    {
        require_object(screenshot, "computer.screenshot")?;
        require_string(screenshot, "artifact_id", "computer.screenshot")?;
        require_string(screenshot, "sha256", "computer.screenshot")?;
        require_integer(screenshot, "bytes", 0, "computer.screenshot")?;
        require_integer(screenshot, "width", 1, "computer.screenshot")?;
        require_integer(screenshot, "height", 1, "computer.screenshot")?;
        require_string(screenshot, "expires_at", "computer.screenshot")?;
    }
    Ok(())
}
