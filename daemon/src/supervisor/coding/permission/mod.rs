mod confinement;

use std::path::Path;

use crate::json::Json;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::process::AcpChild;
use crate::supervisor::coding::protocol;
use crate::supervisor::coding::trace::TraceRecorder;

pub use confinement::{PathCheck, ShellCheck, check_command, check_path};

pub fn handle_permission(
    child: &AcpChild,
    trace: &mut TraceRecorder,
    id: &Json,
    params: &Json,
    workspace: &Path,
    proposals: &mut Vec<OutsideProposal>,
) -> Result<(), CodingError> {
    let allow = match evaluate_permission(params, workspace) {
        Verdict::Allow => true,
        Verdict::Reject { proposal } => {
            if let Some(proposal) = proposal {
                push_proposal(proposals, proposal);
            }
            false
        }
    };
    let value = protocol::permission_response(id, params, allow);
    trace.record_outbound_response(
        &value,
        "session/request_permission response: confinement answer",
    )?;
    child.send_line(&value.to_string())
}

pub fn respond_unsupported(
    child: &AcpChild,
    trace: &mut TraceRecorder,
    id: &Json,
    method: &str,
) -> Result<(), CodingError> {
    let value = protocol::error_response_value(id, -32601, &format!("unsupported method {method}"));
    trace.record_outbound_response(&value, "error response to unsupported client request")?;
    child.send_line(&value.to_string())
}

pub fn push_proposal(proposals: &mut Vec<OutsideProposal>, proposal: OutsideProposal) {
    if proposals.iter().any(|existing| {
        existing.path == proposal.path
            && existing.tool == proposal.tool
            && existing.raw_input == proposal.raw_input
    }) {
        return;
    }
    proposals.push(proposal);
}

pub fn resolve_target_path(workspace: &Path, raw: &str) -> std::path::PathBuf {
    confinement::lexical_path(workspace, raw)
        .unwrap_or_else(|| std::path::PathBuf::from(raw.trim()))
}

#[derive(Clone, Debug)]
pub enum OutsideKind {
    Edit {
        old_string: String,
        new_string: String,
    },
    Write {
        content: String,
    },
    Command {
        command: String,
    },
}

#[derive(Clone, Debug)]
pub struct OutsideProposal {
    pub tool: String,
    pub path: Option<String>,
    pub kind: OutsideKind,
    pub raw_input: Json,
}

#[derive(Clone, Debug)]
pub enum Verdict {
    Allow,
    Reject { proposal: Option<OutsideProposal> },
}

pub fn evaluate_permission(params: &Json, workspace: &Path) -> Verdict {
    let Some(tool_call) = params.get("toolCall") else {
        return Verdict::Reject { proposal: None };
    };
    let raw_input = tool_call
        .get("rawInput")
        .filter(|value| value.as_object().is_some())
        .cloned()
        .unwrap_or_else(|| Json::Object(Vec::new()));
    let tool = tool_name(tool_call, &raw_input);
    match inspect_tool(&tool, &raw_input, workspace) {
        ToolInspection::Inside => Verdict::Allow,
        ToolInspection::Reject { proposal } => Verdict::Reject { proposal },
    }
}

pub fn inspect_tool_activity(
    tool: &str,
    raw_input: &Json,
    workspace: &Path,
) -> Option<OutsideProposal> {
    match inspect_tool(&tool.to_ascii_lowercase(), raw_input, workspace) {
        ToolInspection::Inside => None,
        ToolInspection::Reject { proposal } => proposal,
    }
}

enum ToolInspection {
    Inside,
    Reject { proposal: Option<OutsideProposal> },
}

fn inspect_tool(tool: &str, raw_input: &Json, workspace: &Path) -> ToolInspection {
    match tool {
        "edit" | "write" | "write_file" | "edit_file" | "create_file" | "patch" | "multiedit" => {
            inspect_file_tool(tool, raw_input, workspace)
        }
        "shell" | "bash" | "exec" | "terminal" | "run" | "command" => {
            inspect_shell_tool(tool, raw_input, workspace)
        }
        "read" | "read_file" | "list_dir" | "glob" | "grep" => {
            inspect_read_tool(raw_input, workspace)
        }
        _ => ToolInspection::Reject { proposal: None },
    }
}

fn inspect_file_tool(tool: &str, raw_input: &Json, workspace: &Path) -> ToolInspection {
    let Some(path) = path_field(raw_input) else {
        return ToolInspection::Reject { proposal: None };
    };
    match check_path(workspace, &path) {
        PathCheck::Inside => ToolInspection::Inside,
        PathCheck::Outside => {
            let proposal = file_proposal(tool, raw_input, &path);
            ToolInspection::Reject { proposal }
        }
    }
}

fn inspect_shell_tool(tool: &str, raw_input: &Json, workspace: &Path) -> ToolInspection {
    let Some(command) = raw_input
        .get("command")
        .or_else(|| raw_input.get("cmd"))
        .and_then(Json::as_str)
    else {
        return ToolInspection::Reject { proposal: None };
    };
    match check_command(workspace, command) {
        ShellCheck::Inside => ToolInspection::Inside,
        ShellCheck::Outside { path } => ToolInspection::Reject {
            proposal: Some(OutsideProposal {
                tool: tool.to_string(),
                path,
                kind: OutsideKind::Command {
                    command: command.to_string(),
                },
                raw_input: raw_input.clone(),
            }),
        },
    }
}

fn inspect_read_tool(raw_input: &Json, workspace: &Path) -> ToolInspection {
    let Some(path) = path_field(raw_input) else {
        return ToolInspection::Reject { proposal: None };
    };
    match check_path(workspace, &path) {
        PathCheck::Inside => ToolInspection::Inside,
        PathCheck::Outside => ToolInspection::Reject { proposal: None },
    }
}

fn file_proposal(tool: &str, raw_input: &Json, path: &str) -> Option<OutsideProposal> {
    let kind = if matches!(tool, "edit" | "patch" | "multiedit") {
        let old_string = string_field(raw_input, &["oldString", "old_string", "oldText"])?;
        let new_string = string_field(raw_input, &["newString", "new_string", "newText"])?;
        OutsideKind::Edit {
            old_string,
            new_string,
        }
    } else {
        let content = string_field(raw_input, &["content", "text", "contents"])?;
        OutsideKind::Write { content }
    };
    Some(OutsideProposal {
        tool: tool.to_string(),
        path: Some(path.to_string()),
        kind,
        raw_input: raw_input.clone(),
    })
}

pub fn path_field(input: &Json) -> Option<String> {
    for key in ["path", "filePath", "file", "target", "file_path"] {
        if let Some(value) = input.get(key).and_then(Json::as_str)
            && !value.trim().is_empty()
        {
            return Some(value.to_string());
        }
    }
    None
}

fn string_field(input: &Json, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = input.get(key).and_then(Json::as_str) {
            return Some(value.to_string());
        }
    }
    None
}

fn tool_name(tool_call: &Json, raw_input: &Json) -> String {
    if let Some(tool) = raw_input.get("tool").and_then(Json::as_str) {
        return tool.to_ascii_lowercase();
    }
    if let Some(name) = tool_call.get("name").and_then(Json::as_str) {
        return name.to_ascii_lowercase();
    }
    tool_call
        .get("title")
        .and_then(Json::as_str)
        .unwrap_or("unknown")
        .to_ascii_lowercase()
}
