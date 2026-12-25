use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::{self, Json};

use super::config::McpServerConfig;

const PROTOCOL_VERSION: &str = "2024-11-05";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

pub struct McpCallResult {
    pub text: String,
    pub blocks: Vec<crate::provider::multimodal::ContentBlock>,
    pub is_error: bool,
    pub provider_cost_usd: Option<f64>,
}

pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    receiver: Receiver<Json>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
}

impl McpClient {
    pub fn spawn(config: &McpServerConfig) -> Result<Self, String> {
        let mut command = Command::new(&config.command);
        command
            .args(&config.args)
            .envs(config.env.iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cwd) = &config.cwd {
            command.current_dir(cwd);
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
        let (sender, receiver) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(message) = json::parse(trimmed)
                    && sender.send(message).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin: Some(stdin),
            receiver,
            reader: Some(reader),
            next_id: 1,
        })
    }

    pub fn initialize(&mut self) -> Result<Json, String> {
        let params = Json::object(vec![
            ("protocolVersion", Json::string(PROTOCOL_VERSION)),
            ("capabilities", Json::object(vec![])),
            (
                "clientInfo",
                Json::object(vec![
                    ("name", Json::string("hutch")),
                    ("version", Json::string(env!("CARGO_PKG_VERSION"))),
                ]),
            ),
        ]);
        let result = self.request("initialize", params)?;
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
            let result = self.request("tools/list", params)?;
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
        let params = Json::object(vec![("name", Json::string(name)), ("arguments", arguments)]);
        let result = self.request("tools/call", params)?;
        let is_error = result
            .get("isError")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let mut parts = Vec::new();
        let mut blocks = Vec::new();
        if let Some(content) = result.get("content").and_then(Json::as_array) {
            for item in content {
                parse_content_item(item, &mut parts, &mut blocks)?;
            }
        }
        if parts.is_empty()
            && blocks.is_empty()
            && let Some(structured) = result.get("structuredContent")
        {
            let text = structured.to_string();
            parts.push(text.clone());
            blocks.push(crate::provider::multimodal::ContentBlock::text(text));
        }
        let provider_cost_usd = result
            .get("structuredContent")
            .and_then(|value| value.get("cost_usd"))
            .and_then(Json::as_f64)
            .or_else(|| {
                result
                    .get("_meta")
                    .and_then(|value| value.get("cost_usd"))
                    .and_then(Json::as_f64)
            });
        Ok(McpCallResult {
            text: parts.join("\n"),
            blocks,
            is_error,
            provider_cost_usd,
        })
    }

    pub fn request(&mut self, method: &str, params: Json) -> Result<Json, String> {
        let id = self.next_id;
        self.next_id += 1;
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("id", Json::from(id)),
            ("method", Json::string(method)),
            ("params", params),
        ]);
        self.write_line(&message.to_string())?;
        let deadline = Instant::now() + REQUEST_TIMEOUT;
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
                return Ok(incoming.get("result").cloned().unwrap_or(Json::Null));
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
        }
    }

    fn write_line(&mut self, text: &str) -> Result<(), String> {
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
        let deadline = Instant::now() + Duration::from_millis(300);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
            }
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.close();
    }
}

fn parse_content_item(
    item: &Json,
    parts: &mut Vec<String>,
    blocks: &mut Vec<crate::provider::multimodal::ContentBlock>,
) -> Result<(), String> {
    match item.get("type").and_then(Json::as_str).unwrap_or("") {
        "text" => {
            if let Some(text) = item.get("text").and_then(Json::as_str) {
                parts.push(text.to_string());
                blocks.push(crate::provider::multimodal::ContentBlock::text(text));
            }
        }
        "image" => parse_image_content(item, parts, blocks)?,
        "resource" => parse_resource_content(item, parts, blocks)?,
        other => {
            let notice = format!("[unsupported MCP content type: {other}]");
            parts.push(notice.clone());
            blocks.push(crate::provider::multimodal::ContentBlock::text(notice));
        }
    }
    Ok(())
}

fn parse_image_content(
    item: &Json,
    parts: &mut Vec<String>,
    blocks: &mut Vec<crate::provider::multimodal::ContentBlock>,
) -> Result<(), String> {
    use crate::provider::image::ImageBlock;
    use crate::provider::multimodal::ContentBlock;
    let mime = item
        .get("mimeType")
        .or_else(|| item.get("mime"))
        .and_then(Json::as_str)
        .ok_or_else(|| "image_unsupported: MCP image has no mimeType".to_string())?;
    let data = item
        .get("data")
        .and_then(Json::as_str)
        .ok_or_else(|| "image_invalid: MCP image has no data".to_string())?;
    let alt = item.get("alt").and_then(Json::as_str);
    let image = ImageBlock::from_base64(mime, data, alt)?;
    parts.push(image.marker());
    blocks.push(ContentBlock::Image(image));
    Ok(())
}

fn parse_resource_content(
    item: &Json,
    parts: &mut Vec<String>,
    blocks: &mut Vec<crate::provider::multimodal::ContentBlock>,
) -> Result<(), String> {
    use crate::provider::image::ImageBlock;
    use crate::provider::multimodal::ContentBlock;
    let resource = item
        .get("resource")
        .ok_or_else(|| "image_invalid: MCP resource has no object".to_string())?;
    let mime = resource
        .get("mimeType")
        .and_then(Json::as_str)
        .unwrap_or("");
    if mime.starts_with("image/")
        && let Some(blob) = resource.get("blob").and_then(Json::as_str)
    {
        let image = ImageBlock::from_base64(mime, blob, None)?;
        parts.push(image.marker());
        blocks.push(ContentBlock::Image(image));
        return Ok(());
    }
    if let Some(text) = resource.get("text").and_then(Json::as_str) {
        parts.push(text.to_string());
        blocks.push(ContentBlock::text(text));
        return Ok(());
    }
    let notice = format!("[unsupported MCP resource content type: {mime}]");
    parts.push(notice.clone());
    blocks.push(ContentBlock::text(notice));
    Ok(())
}
