//! Presentation-derived risk and scope for approval cards and detail screens.

use serde_json::{Value, json};

use super::redact;

pub fn risk_json(class: &str) -> Value {
    let (level, reason) = match class {
        "read" => ("Low", "Reads only; nothing changes."),
        "write" => ("Medium", "Changes one file on this computer."),
        "execute" => ("Medium", "Runs a command on this computer."),
        "network" => ("Medium", "Makes a network request."),
        "install" => ("Medium", "Installs software on this computer."),
        "configure" => ("Medium", "Changes configuration on this computer."),
        "delete" => ("High", "Deletes files on this computer. Cannot be undone."),
        "pay" => ("High", "Spends money."),
        "sign" => ("High", "Signs on your behalf."),
        "send" => ("High", "Sends a message that cannot be unsent."),
        _ => ("High", "Review this action carefully."),
    };
    json!({ "level": level, "reason": reason })
}

pub fn scope_text(target_kind: &str, target_value: &str, command: Option<&str>) -> String {
    let value = if target_value.trim().is_empty() {
        command.unwrap_or("")
    } else {
        target_value.trim()
    };
    if value.is_empty() {
        return format!("Target not recorded ({target_kind})");
    }
    redact::redact_text(value).text
}

pub fn command_overview(command: &str, limit: usize) -> (String, String, usize) {
    let redacted = redact::redact_text(command);
    let count = redacted.text.chars().count();
    let (preview, more) = if count > limit {
        let preview = redacted.text.chars().take(limit).collect::<String>();
        (format!("{preview}…"), count - limit)
    } else {
        (redacted.text.clone(), 0)
    };
    (preview, redacted.text, more)
}

pub fn sensitive_json(hidden: usize) -> Value {
    let note = if hidden == 0 {
        "No sensitive values detected in the recorded arguments."
    } else {
        "Hutch attempts to hide values that look like passwords, tokens or keys. This is a pattern-based safety net, not a guarantee; the transcript store still holds the original record."
    };
    json!({
        "hidden": hidden,
        "note": note,
        "hidden_values": hidden,
    })
}
