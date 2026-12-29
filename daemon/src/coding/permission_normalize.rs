//! Engine permission shape normalisation into policy Actions.

use std::path::Path;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;
use crate::supervisor::coding::permission::{PathCheck, ShellCheck, check_command, check_path};

use super::permission::{Normalized, PermissionInput};
use super::permission_actions::{network, path_action};
use super::permission_guard::{blocked_command, blocked_path, is_delete_command};
use super::permission_infer::path_field;

pub(super) fn evaluate_input(
    input: PermissionInput,
    tool: &str,
    summary: &str,
    raw: &Json,
    workspace: &Path,
) -> Normalized {
    match tool {
        "shell" | "bash" | "exec" | "terminal" | "run" | "command" | "shell_command" => {
            shell(input, summary, raw, workspace)
        }
        "edit" | "write" | "write_file" | "edit_file" | "create_file" | "patch" | "multiedit"
        | "apply_patch" => file_write(input, tool, summary, raw, workspace),
        "delete" | "remove" | "rm" | "delete_file" => delete(input, summary, raw, workspace),
        "read" | "read_file" | "list_dir" | "glob" | "grep" | "search" => {
            read_tool(input, summary, raw, workspace)
        }
        "webfetch" | "web_fetch" | "fetch" | "http" | "http_request" => {
            network(input, summary, raw)
        }
        other => Normalized::Deny {
            input,
            reason: format!("tool {other} has no policy normaliser; failing closed"),
            command: None,
        },
    }
}

fn shell(input: PermissionInput, summary: &str, raw: &Json, workspace: &Path) -> Normalized {
    let Some(command) = raw
        .get("command")
        .or_else(|| raw.get("cmd"))
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Normalized::Deny {
            input,
            reason: "shell permission request has no command; failing closed".to_string(),
            command: None,
        };
    };
    if let Some(reason) = blocked_command(command, workspace) {
        return Normalized::Deny {
            input,
            reason,
            command: Some(command.to_string()),
        };
    }
    match check_command(workspace, command) {
        ShellCheck::Inside => {}
        ShellCheck::Outside { .. } => {
            return Normalized::Deny {
                input,
                reason: "command touches a path or indirection outside the workspace".to_string(),
                command: Some(command.to_string()),
            };
        }
    }
    let class = if is_delete_command(command) {
        ActionClass::Delete
    } else {
        ActionClass::Execute
    };
    let action = Action {
        class,
        tool: "shell".to_string(),
        target: Target {
            kind: TargetKind::Command,
            value: command.to_string(),
            display: Some(summary.to_string()),
        },
        intent: String::new(),
        content_summary: Some(summary.to_string()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: class != ActionClass::Delete,
    };
    Normalized::Action {
        input,
        action,
        command: Some(command.to_string()),
    }
}

fn file_write(
    input: PermissionInput,
    tool: &str,
    summary: &str,
    raw: &Json,
    workspace: &Path,
) -> Normalized {
    let Some(raw_path) = path_field(raw) else {
        return Normalized::Deny {
            input,
            reason: format!("{tool} permission request has no path; failing closed"),
            command: None,
        };
    };
    let resolved = super::permission::supervisor_path(workspace, &raw_path);
    if let Some(reason) = blocked_path(&resolved) {
        return Normalized::Deny {
            input,
            reason,
            command: None,
        };
    }
    if check_path(workspace, &raw_path) != PathCheck::Inside {
        return Normalized::Deny {
            input,
            reason: "write target is outside the selected workspace".to_string(),
            command: None,
        };
    }
    let action = path_action(ActionClass::Write, "edit", &resolved, summary, true);
    Normalized::Action {
        input,
        action,
        command: Some(raw_path),
    }
}

fn delete(input: PermissionInput, summary: &str, raw: &Json, workspace: &Path) -> Normalized {
    let Some(raw_path) = path_field(raw) else {
        return Normalized::Deny {
            input,
            reason: "delete permission request has no path; failing closed".to_string(),
            command: None,
        };
    };
    let resolved = super::permission::supervisor_path(workspace, &raw_path);
    if let Some(reason) = blocked_path(&resolved) {
        return Normalized::Deny {
            input,
            reason,
            command: None,
        };
    }
    if check_path(workspace, &raw_path) != PathCheck::Inside {
        return Normalized::Deny {
            input,
            reason: "delete target is outside the selected workspace".to_string(),
            command: None,
        };
    }
    let action = path_action(ActionClass::Delete, "delete", &resolved, summary, false);
    Normalized::Action {
        input,
        action,
        command: Some(raw_path),
    }
}

fn read_tool(input: PermissionInput, summary: &str, raw: &Json, workspace: &Path) -> Normalized {
    let Some(raw_path) = path_field(raw) else {
        return Normalized::Deny {
            input,
            reason: "read permission request has no path; failing closed".to_string(),
            command: None,
        };
    };
    let resolved = super::permission::supervisor_path(workspace, &raw_path);
    if let Some(reason) = blocked_path(&resolved) {
        return Normalized::Deny {
            input,
            reason,
            command: None,
        };
    }
    if check_path(workspace, &raw_path) != PathCheck::Inside {
        return Normalized::Deny {
            input,
            reason: "read target is outside the selected workspace".to_string(),
            command: None,
        };
    }
    let action = path_action(ActionClass::Read, "read", &resolved, summary, true);
    Normalized::Action {
        input,
        action,
        command: Some(raw_path),
    }
}
