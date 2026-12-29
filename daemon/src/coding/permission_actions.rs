//! Network and path Action builders for normalised permission requests.

use std::path::Path;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;

use super::permission::{Normalized, PermissionInput};

pub(super) fn network(input: PermissionInput, summary: &str, raw: &Json) -> Normalized {
    let Some(url) = raw
        .get("url")
        .or_else(|| raw.get("uri"))
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Normalized::Deny {
            input,
            reason: "network permission request has no URL; failing closed".to_string(),
            command: None,
        };
    };
    let action = Action {
        class: ActionClass::Network,
        tool: "webfetch".to_string(),
        target: Target {
            kind: TargetKind::Url,
            value: url.to_string(),
            display: Some(summary.to_string()),
        },
        intent: String::new(),
        content_summary: Some(summary.to_string()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: true,
    };
    Normalized::Action {
        input,
        action,
        command: Some(url.to_string()),
    }
}

pub(super) fn path_action(
    class: ActionClass,
    tool: &str,
    resolved: &Path,
    summary: &str,
    reversible: bool,
) -> Action {
    Action {
        class,
        tool: tool.to_string(),
        target: Target {
            kind: TargetKind::Path,
            value: resolved.to_string_lossy().to_string(),
            display: Some(summary.to_string()),
        },
        intent: String::new(),
        content_summary: Some(summary.to_string()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible,
    }
}
