//! One bridge tool call: run it behind the policy gate with its full
//! arguments, record it in the transcript, and tell the agent what happened.

use std::sync::Arc;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::computer::classify::Classified;
use crate::json::Json;
use crate::policy::PolicyGate;
use crate::provider::multimodal::ContentBlock;
use crate::store::Store;
use crate::tools::{ProposedCall, ToolExecution, ToolHost};

use super::catalog::{BridgeTool, Origin, action_tool};
use super::registry::Grant;
use super::rpc::Runner;

const SOURCE_REF: &str = "hutch:agent-bridge";
const OUTPUT_LIMIT: usize = 48 * 1024;

pub(super) struct Outcome {
    pub is_error: bool,
    pub text: String,
    pub content: Vec<ContentBlock>,
}

pub(super) struct CallContext<'a> {
    pub store: &'a Arc<Store>,
    pub gate: &'a Arc<PolicyGate>,
    pub runner: &'a dyn Runner,
    pub tool: &'a BridgeTool,
    pub grant: &'a Grant,
    pub arguments: Json,
    pub app_data: &'a std::path::Path,
}

pub(super) fn execute(ctx: &CallContext<'_>) -> Outcome {
    let prompt = match open_prompt(ctx) {
        Ok(prompt) => prompt,
        Err(reason) => return refused(&reason),
    };
    let judged = match classify_for_gate(ctx) {
        Ok(judged) => judged,
        Err(outcome) => return outcome,
    };
    let host = ToolHost::new(Arc::clone(ctx.store), Arc::clone(ctx.gate));
    let name = action_tool(&ctx.tool.name);
    let arguments = match expanded_arguments(ctx) {
        Ok(value) => value,
        Err(reason) => return refused(&reason),
    };
    let (action, summary) = match &judged {
        Some(judged) => (
            judged_action(judged, &name, &prompt),
            judged.summary.clone(),
        ),
        None => (
            build_action(ctx, &name, &prompt, &arguments),
            summary(ctx, &arguments),
        ),
    };
    let call = ProposedCall {
        run_id: ctx.grant.run_id.clone(),
        tool_call_id: host.mint_call_id("bridge"),
        tool_name: name.clone(),
        source_ref: SOURCE_REF.to_string(),
        raw_input: raw_input(ctx, &name, action.class, &summary, &arguments),
        action,
        summary,
        receipt_target: format!("hutch:{}", ctx.tool.name),
    };
    let receipt_target = call.receipt_target.clone();
    let result = host.run_guarded_previewed(
        &call,
        || match &judged {
            Some(expected) => {
                ctx.runner
                    .revalidate(&ctx.grant.run_id, ctx.tool, &ctx.arguments, expected)
            }
            None => Ok(()),
        },
        || run_tool(ctx, receipt_target, &arguments),
        || prepare_preview(ctx, judged.as_ref(), &prompt),
    );
    match result {
        Ok(done) => Outcome {
            is_error: !done.executed,
            text: limited(&done.output.unwrap_or_else(|| "no output".to_string())),
            content: done.content,
        },
        Err(error) => refused(&format!("the call could not be recorded: {error}")),
    }
}

fn prepare_preview(
    ctx: &CallContext<'_>,
    judged: Option<&Classified>,
    prompt: &str,
) -> Option<Json> {
    let judged = judged?;
    if ctx.gate.is_private_run(&ctx.grant.run_id) {
        return None;
    }
    match ctx
        .runner
        .approval_preview(&ctx.grant.run_id, ctx.tool, &ctx.arguments, judged, prompt)
    {
        Some(Ok(value)) => Some(value),
        Some(Err(reason)) => {
            eprintln!("hutch agent bridge: approval picture skipped: {reason}");
            None
        }
        None => None,
    }
}

fn classify_for_gate(ctx: &CallContext<'_>) -> Result<Option<Classified>, Outcome> {
    match ctx
        .runner
        .classify(&ctx.grant.run_id, ctx.tool, &ctx.arguments)
    {
        Some(Ok(judged)) => Ok(Some(judged)),
        Some(Err(reason)) => Err(refused_before_gate(ctx, &reason)),
        None => Ok(None),
    }
}

fn open_prompt(ctx: &CallContext<'_>) -> Result<String, String> {
    match ctx.store.run(&ctx.grant.run_id) {
        Ok(Some(detail)) if !detail.run.terminal => Ok(detail.run.prompt),
        Ok(_) => Err("this run has ended, so its tools are closed".to_string()),
        Err(error) => Err(format!("the run could not be read: {error}")),
    }
}

fn expanded_arguments(ctx: &CallContext<'_>) -> Result<Json, String> {
    match ctx.tool.origin {
        Origin::Mail => {
            crate::mail::tools::expand_arguments(ctx.app_data, &ctx.tool.name, &ctx.arguments)
                .map_err(|error| format!("{}: {}", error.code, error.message))
        }
        _ => Ok(ctx.arguments.clone()),
    }
}

fn run_tool(
    ctx: &CallContext<'_>,
    receipt_target: String,
    arguments: &Json,
) -> Result<ToolExecution, String> {
    match ctx.runner.run(&ctx.grant.run_id, ctx.tool, arguments) {
        Ok(value) => {
            let content = crate::provider::multimodal::result_artifact_blocks(ctx.app_data, &value);
            Ok(ToolExecution {
                output: value.to_string(),
                content,
                status: "completed",
                command: None,
                target: Some(receipt_target),
                costs: Vec::new(),
            })
        }
        Err((status, code, message)) => Ok(ToolExecution {
            output: format!("{code} ({status}): {message}"),
            content: Vec::new(),
            status: "failed",
            command: None,
            target: Some(receipt_target),
            costs: Vec::new(),
        }),
    }
}

fn build_action(ctx: &CallContext<'_>, name: &str, prompt: &str, arguments: &Json) -> Action {
    let workspace = ctx.gate.files().workspace.to_string_lossy().to_string();
    if ctx.tool.origin == Origin::Mail && ctx.tool.name == "mail_send" {
        return mail_send_action(ctx, name, prompt, arguments);
    }
    let value = if matches!(ctx.tool.origin, Origin::Skills | Origin::Mail) {
        workspace.clone()
    } else {
        path_argument(arguments).unwrap_or(workspace)
    };
    Action {
        class: ctx.tool.class,
        tool: name.to_string(),
        target: Target {
            kind: TargetKind::Path,
            value,
            display: Some(format!("Hutch tool {}", ctx.tool.name)),
        },
        intent: prompt.to_string(),
        content_summary: Some(summary(ctx, arguments)),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: matches!(ctx.tool.class, ActionClass::Read | ActionClass::Write),
    }
}

fn mail_send_action(ctx: &CallContext<'_>, name: &str, prompt: &str, arguments: &Json) -> Action {
    let mut recipients = crate::mail::util::arr_strings(arguments, "to");
    recipients.extend(crate::mail::util::arr_strings(arguments, "cc"));
    recipients.extend(crate::mail::util::arr_strings(arguments, "bcc"));
    let attachments = arguments
        .get("attachments")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| hutch_policy::Attachment {
                    name: crate::mail::util::str_field(item, "name").to_string(),
                    size_bytes: item.get("size_bytes").and_then(Json::as_u64).unwrap_or(0),
                    content_type: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let review = arguments
        .get("review")
        .and_then(Json::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| summary(ctx, arguments));
    Action {
        class: ActionClass::Send,
        tool: name.to_string(),
        target: Target {
            kind: TargetKind::Recipient,
            value: if recipients.is_empty() {
                "no recipients".to_string()
            } else {
                recipients.join(", ")
            },
            display: Some("Email draft".to_string()),
        },
        intent: prompt.to_string(),
        content_summary: Some(review),
        recipients,
        attachments,
        amount: None,
        reversible: false,
    }
}

/// The file a call names, if it names one directly. A call that names none acts
/// on Hutch's own project and plan state for the workspace, so it is judged
/// against the workspace itself.
fn path_argument(arguments: &Json) -> Option<String> {
    ["path", "source", "output", "input"]
        .iter()
        .find_map(|key| {
            arguments
                .get(key)
                .and_then(Json::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string)
        })
}

fn raw_input(
    ctx: &CallContext<'_>,
    name: &str,
    class: ActionClass,
    summary: &str,
    arguments: &Json,
) -> Json {
    Json::object(vec![
        ("tool", Json::string(name)),
        ("class", Json::string(class.as_str())),
        ("arguments", arguments.clone()),
        (
            "card",
            Json::object(vec![
                (
                    "title",
                    Json::string(format!("Hutch tool: {}", ctx.tool.name)),
                ),
                ("class", Json::string(class.as_str())),
                ("summary", Json::string(summary)),
            ]),
        ),
    ])
}

/// A browser action as classify.rs judged it from the page Hutch saw.
fn judged_action(judged: &Classified, name: &str, prompt: &str) -> Action {
    Action {
        class: judged.class,
        tool: name.to_string(),
        target: Target {
            kind: judged.target_kind,
            value: judged.target.clone(),
            display: Some(judged.display.clone()),
        },
        intent: prompt.to_string(),
        content_summary: Some(judged.summary.clone()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: judged.reversible,
    }
}

/// A call classify.rs refused (a password field, an address that is not a
/// web page, a ref Hutch never saw): nothing ran, and the refusal is recorded.
fn refused_before_gate(ctx: &CallContext<'_>, reason: &str) -> Outcome {
    let raw = Json::object(vec![
        ("event", Json::string("tool_refused")),
        ("tool", Json::string(&ctx.tool.name)),
        ("reason", Json::string(reason)),
    ]);
    if let Err(error) = ctx
        .store
        .append_unmapped(&ctx.grant.run_id, SOURCE_REF, reason, raw)
    {
        eprintln!("hutch agent bridge: cannot record a refusal: {error}");
    }
    refused(reason)
}

fn summary(ctx: &CallContext<'_>, arguments: &Json) -> String {
    if ctx.tool.origin == Origin::Mail
        && ctx.tool.name == "mail_send"
        && let Some(text) = arguments.get("summary").and_then(Json::as_str)
        && !text.is_empty()
    {
        return text.chars().take(240).collect();
    }
    let mut parts = Vec::new();
    if let Some(fields) = arguments.as_object() {
        for (key, value) in fields.iter().take(3) {
            if let Some(text) = value.as_str() {
                parts.push(format!("{key}={text}"));
            }
        }
    }
    let detail = parts.join(", ");
    let text = if detail.is_empty() {
        ctx.tool.name.clone()
    } else {
        format!("{} {detail}", ctx.tool.name)
    };
    text.chars().take(120).collect()
}

fn refused(reason: &str) -> Outcome {
    Outcome {
        is_error: true,
        text: reason.to_string(),
        content: Vec::new(),
    }
}

fn limited(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT {
        return text.to_string();
    }
    let mut end = OUTPUT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[output cut at {OUTPUT_LIMIT} bytes]", &text[..end])
}
