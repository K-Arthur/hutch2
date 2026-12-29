//! The MCP messages the bridge speaks: initialize, tools/list, tools/call.
//!
//! The agent process sees an ordinary MCP server. This is the daemon end of the
//! stdio bridge that ZeroClaw starts for each session.

use std::sync::Arc;

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::store::Store;

use super::SERVER_NAME;
use super::call::{self, CallContext, Outcome};
use super::catalog::{BridgeTool, is_person_only};
use super::registry::{Grant, Registry};

const PROTOCOL: &str = "2024-11-05";
const METHOD_NOT_FOUND: i64 = -32601;
const UNAUTHORIZED: i64 = -32001;

/// Runs one tool against the media or Studio service. The bridge decides
/// whether the call may happen; the runner only does it.
pub trait Runner: Send + Sync {
    fn run(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        arguments: &Json,
    ) -> Result<Json, (u16, String, String)>;

    /// For tools whose class depends on what they act on (browser use): the
    /// class and target judged now. `None` keeps the catalog's class.
    fn classify(
        &self,
        _run_id: &str,
        _tool: &BridgeTool,
        _arguments: &Json,
    ) -> Option<Result<crate::computer::classify::Classified, String>> {
        None
    }

    /// The computer approval payload (sentence, target, picture), prepared
    /// only when the gate parks a browser action for a person.
    fn approval_preview(
        &self,
        _run_id: &str,
        _tool: &BridgeTool,
        _arguments: &Json,
        _judged: &crate::computer::classify::Classified,
        _prompt: &str,
    ) -> Option<Result<Json, String>> {
        None

    }

    /// Called after a person approves a parked call and before it runs: the
    /// action must still be the one they approved. A changed target refuses.
    fn revalidate(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        arguments: &Json,
        expected: &crate::computer::classify::Classified,
    ) -> Result<(), String> {
        match self.classify(run_id, tool, arguments) {
            Some(Ok(now)) if &now == expected => Ok(()),
            Some(Ok(now)) => Err(format!(
                "the action changed after approval: approved {} on {}, now {} on {}",
                expected.summary, expected.target, now.summary, now.target
            )),
            Some(Err(reason)) => Err(reason),
            None => Ok(()),
        }
    }
}

pub struct Context<'a> {
    pub registry: &'a Registry,
    pub store: &'a Arc<Store>,
    pub gate: &'a Arc<PolicyGate>,
    pub catalog: &'a [BridgeTool],
    pub runner: &'a dyn Runner,
    pub app_data: &'a std::path::Path,
}

pub struct Reply {
    pub status: u16,
    pub body: Option<Json>,
}

pub fn handle(ctx: &Context<'_>, bearer: &str, message: &Json) -> Reply {
    let id = message.get("id").cloned();
    let Some(method) = message.get("method").and_then(Json::as_str) else {
        return reply(200, id, Err((-32600, "not a JSON-RPC request".to_string())));
    };
    if method == "initialize" {
        return initialize(ctx, bearer, id);
    }
    let Some(grant) = ctx.registry.resolve(bearer) else {
        return reply(
            401,
            id,
            Err((UNAUTHORIZED, "the bridge session is not valid".to_string())),
        );
    };
    let Some(id) = id else {
        return Reply {
            status: 202,
            body: None,
        };
    };
    let result = match method {
        "ping" => Ok(Json::object(vec![])),
        "tools/list" => Ok(tools_list(ctx, &grant)),
        "tools/call" => Ok(tools_call(ctx, &grant, message.get("params"))),
        other => Err((METHOD_NOT_FOUND, format!("unknown method {other}"))),
    };
    reply(200, Some(id), result)
}

fn initialize(ctx: &Context<'_>, bearer: &str, id: Option<Json>) -> Reply {
    match ctx.registry.claim(bearer) {
        Ok((session, _)) => {
            let mut reply = reply(200, id, Ok(initialize_result()));
            if let Some(Json::Object(fields)) = reply.body.as_mut() {
                fields.push(("hutch_session".to_string(), Json::string(session)));
            }
            reply
        }
        Err(refusal) => reply(401, id, Err((UNAUTHORIZED, refusal.message().to_string()))),
    }
}

fn initialize_result() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::string(PROTOCOL)),
        (
            "capabilities",
            Json::object(vec![(
                "tools",
                Json::object(vec![("listChanged", Json::from(false))]),
            )]),
        ),
        (
            "serverInfo",
            Json::object(vec![
                ("name", Json::string(SERVER_NAME)),
                ("version", Json::string(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
    ])
}

fn tools_list(ctx: &Context<'_>, grant: &Grant) -> Json {
    let tools = grant
        .tools
        .iter()
        .filter_map(|name| ctx.catalog.iter().find(|tool| &tool.name == name))
        .map(|tool| {
            Json::object(vec![
                ("name", Json::string(&tool.name)),
                ("description", Json::string(&tool.description)),
                ("inputSchema", tool.input_schema.clone()),
            ])
        })
        .collect();
    Json::object(vec![("tools", Json::Array(tools))])
}

fn tools_call(ctx: &Context<'_>, grant: &Grant, params: Option<&Json>) -> Json {
    let name = params
        .and_then(|params| params.get("name"))
        .and_then(Json::as_str)
        .unwrap_or("");
    let arguments = params
        .and_then(|params| params.get("arguments"))
        .cloned()
        .unwrap_or_else(|| Json::object(vec![]));
    let offered = grant.tools.iter().any(|tool| tool == name);
    let tool = ctx.catalog.iter().find(|tool| tool.name == name);
    let outcome = match tool {
        Some(tool) if offered && !is_person_only(name) => call::execute(&CallContext {
            store: ctx.store,
            gate: ctx.gate,
            runner: ctx.runner,
            tool,
            grant,
            arguments,
            app_data: ctx.app_data,
        }),
        _ => refuse_unoffered(ctx, grant, name),
    };
    tool_result(&outcome)
}

fn refuse_unoffered(ctx: &Context<'_>, grant: &Grant, name: &str) -> Outcome {
    let reason = format!("tool {name} is not offered to this run; it was not run");
    let raw = Json::object(vec![
        ("event", Json::string("tool_refused")),
        ("tool", Json::string(name)),
        ("bot", Json::string(&grant.bot_id)),
        ("reason", Json::string(&reason)),
    ]);
    if let Err(error) = ctx
        .store
        .append_unmapped(&grant.run_id, "hutch:agent-bridge", &reason, raw)
    {
        eprintln!("hutch agent bridge: cannot record a refused tool: {error}");
    }
    Outcome {
        is_error: true,
        text: reason,
        content: Vec::new(),
    }
}

fn tool_result(outcome: &Outcome) -> Json {
    use crate::provider::multimodal::ContentBlock;
    let mut content = vec![Json::object(vec![
        ("type", Json::string("text")),
        ("text", Json::string(&outcome.text)),
    ])];
    for block in &outcome.content {
        match block {
            ContentBlock::Image(image) => {
                let mut entries = vec![
                    ("type".to_string(), Json::string("image")),
                    ("data".to_string(), Json::string(&image.data_base64)),
                    ("mimeType".to_string(), Json::string(&image.mime)),
                ];
                if let Some(alt) = &image.alt {
                    entries.push(("alt".to_string(), Json::string(alt)));
                }
                content.push(Json::Object(entries));
            }
            ContentBlock::Text(text) if !text.is_empty() && text != &outcome.text => {
                content.push(Json::object(vec![
                    ("type", Json::string("text")),
                    ("text", Json::string(text)),
                ]));
            }
            ContentBlock::Text(_) => {}
        }
    }
    Json::object(vec![
        ("content", Json::Array(content)),
        ("isError", Json::from(outcome.is_error)),
    ])
}

fn reply(status: u16, id: Option<Json>, result: Result<Json, (i64, String)>) -> Reply {
    let mut fields = vec![("jsonrpc".to_string(), Json::string("2.0"))];
    fields.push(("id".to_string(), id.unwrap_or(Json::Null)));
    match result {
        Ok(value) => fields.push(("result".to_string(), value)),
        Err((code, message)) => fields.push((
            "error".to_string(),
            Json::object(vec![
                ("code", Json::from(code)),
                ("message", Json::string(message)),
            ]),
        )),
    }
    Reply {
        status,
        body: Some(Json::Object(fields)),
    }
}
