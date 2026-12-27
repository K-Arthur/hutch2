use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::Json;

use super::config::{ContentPolicy, McpServerConfig};
use super::content::{McpCallResult, ParseOptions, parse_call_result};
use super::logs::{LogBuffer, Redactor};
use super::process::{duration_secs, spawn_reader, spawn_stderr_reader, wait_or_kill};

#[derive(Clone)]
pub struct McpTool {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Option<Json>,
    pub canonical_name: String,
}

impl McpTool {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("name", Json::string(&self.name)),
            ("description", Json::from(self.description.clone())),
            (
                "input_schema",
                self.input_schema.clone().unwrap_or(Json::Null),
            ),
            ("canonical_name", Json::string(&self.canonical_name)),
        ])
    }
}

pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    receiver: Receiver<Json>,
    reader: Option<JoinHandle<()>>,
    stderr_reader: Option<JoinHandle<()>>,
    logs: Arc<LogBuffer>,
    server_name: String,
    next_id: u64,
    connect_timeout: Duration,
    tool_timeout: Duration,
    max_line_bytes: usize,
    max_output_bytes: usize,
}

impl McpClient {
    /// Legacy spawn using raw config env and default limits (kept for CLI and
    /// existing callers; the daemon registry uses `spawn_with`).
    pub fn spawn(config: &McpServerConfig) -> Result<Self, String> {
        let logs = LogBuffer::new(Redactor::plain(Vec::new()));
        Self::spawn_with(config, config.env.clone(), logs)
    }

    pub fn spawn_with(
        config: &McpServerConfig,
        env: BTreeMap<String, String>,
        logs: Arc<LogBuffer>,
    ) -> Result<Self, String> {
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .env_clear()
            .envs(super::stdio_env::base_env())
            .envs(env.iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|error| {
            format!(
                "cannot start MCP server {} ({}): {error}",
                config.name, config.command
            )
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("MCP server {} has no stdin", config.name))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("MCP server {} has no stdout", config.name))?;
        let max_line = config.max_output_bytes.max(64 * 1024);
        let (receiver, reader) = spawn_reader(stdout, max_line, Arc::clone(&logs));
        let stderr_reader = spawn_stderr_reader(child.stderr.take(), Arc::clone(&logs));
        Ok(Self {
            child,
            stdin: Some(stdin),
            receiver,
            reader: Some(reader),
            stderr_reader,
            logs,
            server_name: config.name.clone(),
            next_id: 1,
            connect_timeout: duration_secs(config.connect_timeout_s),
            tool_timeout: duration_secs(config.tool_timeout_s),
            max_line_bytes: max_line,
            max_output_bytes: config.max_output_bytes,
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn logs(&self) -> &Arc<LogBuffer> {
        &self.logs
    }

    pub fn initialize(&mut self) -> Result<Json, String> {
        let params = Json::object(vec![
            ("protocolVersion", Json::string(super::version::OFFERED)),
            ("capabilities", Json::object(vec![])),
            (
                "clientInfo",
                Json::object(vec![
                    ("name", Json::string("hutch")),
                    ("version", Json::string(env!("CARGO_PKG_VERSION"))),
                ]),
            ),
        ]);
        let result = self.request_with_timeout("initialize", params, self.connect_timeout)?;
        super::version::negotiated(&result)?;
        self.notify("notifications/initialized", Json::object(vec![]))?;
        Ok(result)
    }

    pub fn notify(&mut self, method: &str, params: Json) -> Result<(), String> {
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("method", Json::string(method)),
            ("params", params),
        ]);
        self.write_line(&message.to_string())
    }

    pub fn list_tools(&mut self) -> Result<Vec<McpTool>, String> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let params = match &cursor {
                Some(value) => Json::object(vec![("cursor", Json::string(value))]),
                None => Json::object(vec![]),
            };
            let result = self.request_with_timeout("tools/list", params, self.tool_timeout)?;
            let items = result
                .get("tools")
                .and_then(Json::as_array)
                .ok_or_else(|| "MCP tools/list result has no tools array".to_string())?;
            for item in items {
                let name = item
                    .get("name")
                    .and_then(Json::as_str)
                    .ok_or_else(|| "MCP tool has no name".to_string())?
                    .to_string();
                tools.push(McpTool {
                    canonical_name: String::new(),
                    name,
                    description: item
                        .get("description")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    input_schema: item.get("inputSchema").cloned(),
                });
            }
            cursor = result
                .get("nextCursor")
                .and_then(Json::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    pub fn call_tool(&mut self, name: &str, arguments: Json) -> Result<McpCallResult, String> {
        let server_name = self.server_name.clone();
        let opts = ParseOptions {
            server: &server_name,
            tool: name,
            workspace: None,
            content: ContentPolicy::default(),
            max_output_bytes: self.max_output_bytes,
        };
        self.call_tool_with(name, arguments, &opts)
    }

    pub fn call_tool_with(
        &mut self,
        name: &str,
        arguments: Json,
        opts: &ParseOptions<'_>,
    ) -> Result<McpCallResult, String> {
        let params = Json::object(vec![("name", Json::string(name)), ("arguments", arguments)]);
        let result = self.request_with_timeout("tools/call", params, self.tool_timeout)?;
        let mut parsed = parse_call_result(&result, opts)?;
        parsed.text = self.logs.redact(&parsed.text);
        Ok(parsed)
    }

    pub fn request(&mut self, method: &str, params: Json) -> Result<Json, String> {
        self.request_with_timeout(method, params, self.tool_timeout)
    }

    pub fn request_with_timeout(
        &mut self,
        method: &str,
        params: Json,
        timeout: Duration,
    ) -> Result<Json, String> {
        let id = self.next_id;
        self.next_id += 1;
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("id", Json::from(id)),
            ("method", Json::string(method)),
            ("params", params),
        ]);
        self.write_line(&message.to_string())?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("MCP request {method} timed out"));
            }
            let incoming = match self.receiver.recv_timeout(remaining) {
                Ok(value) => value,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!("MCP request {method} timed out"));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(format!("MCP server closed before answering {method}"));
                }
            };
            if let Some(reply) = self.handle_incoming(incoming, id, method)? {
                return Ok(reply);
            }
        }
    }

    fn handle_incoming(
        &mut self,
        incoming: Json,
        id: u64,
        method: &str,
    ) -> Result<Option<Json>, String> {
        if let Some(reply_id) = incoming.get("id").and_then(Json::as_i64)
            && reply_id == id as i64
        {
            if let Some(error) = incoming.get("error") {
                let message = error
                    .get("message")
                    .and_then(Json::as_str)
                    .unwrap_or("MCP error");
                return Err(format!("MCP {method} failed: {message}"));
            }
            return Ok(Some(incoming.get("result").cloned().unwrap_or(Json::Null)));
        }
        if incoming.get("method").is_some() && incoming.get("id").is_some() {
            let reply_id = incoming.get("id").cloned().unwrap_or(Json::Null);
            let error = Json::object(vec![
                ("jsonrpc", Json::string("2.0")),
                ("id", reply_id),
                (
                    "error",
                    Json::object(vec![
                        ("code", Json::from(-32601)),
                        (
                            "message",
                            Json::string("client does not implement this request"),
                        ),
                    ]),
                ),
            ]);
            self.write_line(&error.to_string())?;
        }
        Ok(None)
    }

    fn write_line(&mut self, text: &str) -> Result<(), String> {
        if text.len() > self.max_line_bytes {
            return Err("MCP request exceeds max_output_bytes".to_string());
        }
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| "MCP client is closed".to_string())?;
        stdin
            .write_all(text.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .and_then(|_| stdin.flush())
            .map_err(|error| format!("cannot write to MCP server: {error}"))
    }

    pub fn close(&mut self) {
        self.stdin.take();
        wait_or_kill(&mut self.child);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn parse_result_with_workspace(
    result: &Json,
    server: &str,
    tool: &str,
    workspace: Option<&Path>,
    content: ContentPolicy,
    max_output_bytes: usize,
) -> Result<McpCallResult, String> {
    let opts = ParseOptions {
        server,
        tool,
        workspace,
        content,
        max_output_bytes,
    };
    parse_call_result(result, &opts)
}
