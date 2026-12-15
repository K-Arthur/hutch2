use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

const CALL_ID: &str = "practice-call-1";
const APPROVAL_ID: &str = "practice-approval-1";
const PERMISSION_ID: &str = "practice-permission-1";

struct State {
    session: Option<String>,
    prompt_id: Option<Value>,
}

pub fn run() -> ! {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut state = State {
        session: None,
        prompt_id: None,
    };
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match message.get("method").and_then(Value::as_str) {
            Some(method) => handle_request(&mut stdout, method, id, &message, &mut state),
            None if id.as_str() == Some(PERMISSION_ID) => handle_permission(
                &mut stdout,
                &message,
                state.prompt_id.take(),
                state.session.clone(),
            ),
            None => {}
        }
    }
    std::process::exit(0)
}

fn handle_request(
    stdout: &mut std::io::Stdout,
    method: &str,
    id: Value,
    message: &Value,
    state: &mut State,
) {
    match method {
        "initialize" => send(
            stdout,
            json!({ "jsonrpc": "2.0", "id": id, "result": { "agentCapabilities": {} } }),
        ),
        "session/new" => {
            let new_session = format!("practice-session-{}", std::process::id());
            state.session = Some(new_session.clone());
            send(
                stdout,
                json!({ "jsonrpc": "2.0", "id": id, "result": { "sessionId": new_session } }),
            );
        }
        "session/prompt" => {
            let sid = message
                .get("params")
                .and_then(|params| params.get("sessionId"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| state.session.clone())
                .unwrap_or_default();
            state.session = Some(sid.clone());
            state.prompt_id = Some(id);
            send_notification(stdout, text_update(&sid));
            send_notification(stdout, tool_call(&sid));
            send(stdout, permission_request(&sid));
        }
        "session/cancel" => {
            send(stdout, json!({ "jsonrpc": "2.0", "id": id, "result": {} }));
            if let (Some(prompt), Some(sid)) = (state.prompt_id.take(), state.session.clone()) {
                send(
                    stdout,
                    json!({
                        "jsonrpc": "2.0",
                        "id": prompt,
                        "result": { "sessionId": sid, "stopReason": "cancelled", "content": "Practice cancelled." }
                    }),
                );
            }
        }
        "session/stop" => send(
            stdout,
            json!({ "jsonrpc": "2.0", "id": id, "result": { "stopped": true } }),
        ),
        _ => {}
    }
}

fn handle_permission(
    stdout: &mut std::io::Stdout,
    message: &Value,
    prompt_id: Option<Value>,
    session: Option<String>,
) {
    let selected = message
        .get("result")
        .and_then(|result| result.get("outcome"))
        .and_then(|outcome| outcome.get("optionId"))
        .and_then(Value::as_str)
        .unwrap_or("reject-once");
    let allowed = selected == "allow-once" || selected == "allow-always";
    let sid = session.unwrap_or_default();
    let output = if allowed {
        match write_practice_file() {
            Ok(path) => format!("wrote {}", path.display()),
            Err(error) => format!("failed: {error}"),
        }
    } else {
        "Denied by user".to_string()
    };
    let status = if allowed && !output.starts_with("failed") {
        "completed"
    } else {
        "failed"
    };
    send_notification(
        stdout,
        json!({
            "sessionId": sid,
            "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": CALL_ID,
                "status": status,
                "name": "write_file",
                "rawOutput": output
            }
        }),
    );
    if let Some(prompt) = prompt_id {
        send(
            stdout,
            json!({
                "jsonrpc": "2.0",
                "id": prompt,
                "result": {
                    "sessionId": sid,
                    "stopReason": "end_turn",
                    "content": "Practice approval decided."
                }
            }),
        );
    }
}

fn write_practice_file() -> Result<PathBuf, String> {
    let root = std::env::var_os("HUTCH_PRACTICE_WORKSPACE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let path = root.join("practice.txt");
    std::fs::write(&path, "Hutch practice approval.\n")
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(path)
}

fn text_update(sid: &str) -> Value {
    json!({
        "sessionId": sid,
        "update": {
            "sessionUpdate": "agent_message_chunk",
            "content": {
                "type": "text",
                "text": "This is the practice approval. The action is a scripted practice file, not your real work."
            }
        }
    })
}

fn tool_call(sid: &str) -> Value {
    json!({
        "sessionId": sid,
        "update": {
            "sessionUpdate": "tool_call",
            "toolCallId": CALL_ID,
            "name": "write_file",
            "title": "Practice: write practice.txt",
            "rawInput": {
                "tool": "write_file",
                "path": "practice.txt",
                "content": "Hutch practice approval.\n"
            },
            "status": "pending",
            "kind": "edit",
            "content": [{ "type": "content", "content": { "type": "text", "text": "path: practice.txt" } }]
        }
    })
}

fn permission_request(sid: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": PERMISSION_ID,
        "method": "session/request_permission",
        "params": {
            "sessionId": sid,
            "options": [
                { "optionId": "allow-once", "kind": "allow_once" },
                { "optionId": "allow-always", "kind": "allow_always" },
                { "optionId": "reject-once", "kind": "reject_once" }
            ],
            "toolCall": {
                "toolCallId": APPROVAL_ID,
                "name": "write_file",
                "title": "Practice: write practice.txt",
                "kind": "edit",
                "status": "pending",
                "rawInput": { "tool": "write_file", "path": "practice.txt", "content": "Hutch practice approval.\n" },
                "content": [{ "type": "content", "content": { "type": "text", "text": "path: practice.txt" } }]
            }
        }
    })
}

fn send_notification(stdout: &mut std::io::Stdout, params: Value) {
    send(
        stdout,
        json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }),
    );
}

fn send(stdout: &mut std::io::Stdout, value: Value) {
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}
