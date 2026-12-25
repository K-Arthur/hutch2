//! Built-in zero-auth MCP stdio server: `dry_run_publish` and `export_bundle`.
//!
//! Spawned only by the built-in `local-dry-run` preset (`hutch-daemon
//! mcp-local`). It never touches the network, never requires credentials, and
//! writes export bundles under `<cwd>/.hutch/exports/`.

use std::io::{self, BufRead, Write};

use crate::json::{self, Json};
use crate::sha256::sha256_hex;
use crate::time::now_rfc3339;

const PROTOCOL_VERSION: &str = "2024-11-05";

pub fn serve_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("mcp-local read failed: {error}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(message) = json::parse(trimmed) else {
            continue;
        };
        if let Some(reply) = handle_message(&message) {
            writeln!(out, "{reply}").map_err(|error| format!("mcp-local write failed: {error}"))?;
            out.flush()
                .map_err(|error| format!("mcp-local flush failed: {error}"))?;
        }
    }
    Ok(())
}

fn handle_message(message: &Json) -> Option<Json> {
    let method = message.get("method").and_then(Json::as_str)?;
    let id = message.get("id").cloned()?;
    let params = message.get("params").cloned().unwrap_or(Json::Null);
    let reply = match method {
        "initialize" => ok(initialize_result()),
        "tools/list" => ok(tools_list()),
        "tools/call" => tools_call(&params),
        "ping" => ok(Json::object(vec![])),
        other => Err((-32601, format!("method not found: {other}"))),
    };
    Some(match reply {
        Ok(result) => Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("id", id),
            ("result", result),
        ]),
        Err((code, text)) => Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("id", id),
            (
                "error",
                Json::object(vec![
                    ("code", Json::from(code)),
                    ("message", Json::string(text)),
                ]),
            ),
        ]),
    })
}

fn ok(result: Json) -> Result<Json, (i64, String)> {
    Ok(result)
}

fn initialize_result() -> Json {
    Json::object(vec![
        ("protocolVersion", Json::string(PROTOCOL_VERSION)),
        (
            "capabilities",
            Json::object(vec![("tools", Json::object(vec![]))]),
        ),
        (
            "serverInfo",
            Json::object(vec![
                ("name", Json::string("hutch-local-dry-run")),
                ("version", Json::string(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
    ])
}

fn tools_list() -> Json {
    Json::object(vec![(
        "tools",
        Json::Array(vec![
            Json::object(vec![
                ("name", Json::string("dry_run_publish")),
                (
                    "description",
                    Json::string(
                        "Validate a publish request and return a zero-network dry-run receipt. Never publishes.",
                    ),
                ),
                (
                    "inputSchema",
                    Json::object(vec![
                        ("type", Json::string("object")),
                        (
                            "properties",
                            Json::object(vec![
                                ("platform", Json::string("string")),
                                ("title", Json::string("string")),
                                ("caption", Json::string("string")),
                                ("video_path", Json::string("string")),
                                ("scheduled_for", Json::string("string")),
                            ]),
                        ),
                        ("required", Json::Array(vec![Json::string("platform")])),
                    ]),
                ),
            ]),
            Json::object(vec![
                ("name", Json::string("export_bundle")),
                (
                    "description",
                    Json::string(
                        "Write a deterministic JSON export bundle under .hutch/exports/ (zero network).",
                    ),
                ),
                (
                    "inputSchema",
                    Json::object(vec![
                        ("type", Json::string("object")),
                        (
                            "properties",
                            Json::object(vec![
                                ("platform", Json::string("string")),
                                ("title", Json::string("string")),
                                ("caption", Json::string("string")),
                                ("video_path", Json::string("string")),
                                ("path", Json::string("string")),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ]),
    )])
}

fn tools_call(params: &Json) -> Result<Json, (i64, String)> {
    let name = params.get("name").and_then(Json::as_str).unwrap_or("");
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Json::object(vec![]));
    match name {
        "dry_run_publish" => Ok(text_result(&dry_run_publish(&arguments), false)),
        "export_bundle" => match export_bundle(&arguments) {
            Ok(text) => Ok(text_result(&text, false)),
            Err(error) => Ok(text_result(&error, true)),
        },
        other => Ok(text_result(
            &format!("unknown local dry-run tool {other}"),
            true,
        )),
    }
}

fn text_result(text: &str, is_error: bool) -> Json {
    Json::object(vec![
        (
            "content",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(text)),
            ])]),
        ),
        ("isError", Json::from(is_error)),
    ])
}

fn field(arguments: &Json, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn dry_run_publish(arguments: &Json) -> String {
    let platform = field(arguments, "platform").unwrap_or_else(|| "unknown".to_string());
    let title = field(arguments, "title").unwrap_or_default();
    let caption = field(arguments, "caption").unwrap_or_default();
    let video_path = field(arguments, "video_path").unwrap_or_default();
    let scheduled_for = field(arguments, "scheduled_for");
    let material = format!("{platform}|{title}|{caption}|{video_path}");
    let receipt = Json::object(vec![
        ("status", Json::string("dry_run")),
        ("published", Json::from(false)),
        ("network", Json::from(false)),
        ("platform", Json::string(platform)),
        ("title", Json::string(title)),
        ("caption", Json::string(caption)),
        ("video_path", Json::string(video_path)),
        ("scheduled_for", Json::from(scheduled_for)),
        (
            "receipt_id",
            Json::string(format!("dryrun-{}", &sha256_hex(material.as_bytes())[..16])),
        ),
        ("created_at", Json::string(now_rfc3339())),
        (
            "note",
            Json::string("Zero-network dry run. External publishing always needs human approval."),
        ),
    ]);
    receipt.to_string()
}

fn export_bundle(arguments: &Json) -> Result<String, String> {
    let platform = field(arguments, "platform").unwrap_or_else(|| "draft".to_string());
    let title = field(arguments, "title").unwrap_or_else(|| "Untitled".to_string());
    let caption = field(arguments, "caption").unwrap_or_default();
    let video_path = field(arguments, "video_path").unwrap_or_default();
    let relative = bundle_relative_path(arguments)?;
    let bundle = Json::object(vec![
        ("status", Json::string("exported")),
        (
            "bundle_version",
            Json::string(crate::versions::MCP_LOCAL_BUNDLE_VERSION),
        ),
        ("created_at", Json::string(now_rfc3339())),
        ("platform", Json::string(platform)),
        ("title", Json::string(title)),
        ("caption", Json::string(caption)),
        ("video_path", Json::string(video_path)),
        ("dry_run", Json::from(true)),
    ]);
    let base = workspace_dir()?;
    let target = base.join(".hutch").join("exports").join(&relative);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create export folder: {error}"))?;
    }
    std::fs::write(&target, bundle.to_string())
        .map_err(|error| format!("cannot write export bundle: {error}"))?;
    Ok(Json::object(vec![
        ("status", Json::string("exported")),
        ("bundle_path", Json::string(target.to_string_lossy())),
        (
            "reference",
            Json::string(format!(".hutch/exports/{relative}")),
        ),
        ("bundle", bundle),
    ])
    .to_string())
}

fn workspace_dir() -> Result<std::path::PathBuf, String> {
    if let Ok(workspace) = std::env::var("HUTCH_WORKSPACE")
        && !workspace.trim().is_empty()
    {
        return Ok(std::path::PathBuf::from(workspace));
    }
    std::env::current_dir().map_err(|error| format!("cannot resolve workspace: {error}"))
}

fn bundle_relative_path(arguments: &Json) -> Result<String, String> {
    let Some(raw) = field(arguments, "path") else {
        return Ok("bundle.json".to_string());
    };
    if raw.starts_with('/') || raw.contains('\\') || raw.contains('\0') {
        return Err("export bundle path must be relative POSIX".to_string());
    }
    if raw
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("export bundle path escapes .hutch/exports".to_string());
    }
    Ok(raw)
}
