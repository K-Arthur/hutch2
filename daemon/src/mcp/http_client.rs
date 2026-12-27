//! HTTP MCP client for Streamable HTTP and SSE transports.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::json::{self, Json};

use super::config::McpServerConfig;
use super::content::{McpCallResult, ParseOptions, parse_call_result};
use super::http_raw::http_post;
use super::logs::LogBuffer;
use super::net_guard::{Admitted, admit, parse_target};
use super::protocol::McpTool;
use super::sse::SseReader;

enum HttpMode {
    Streamable,
    Sse,
}

pub struct HttpMcpClient {
    mode: HttpMode,
    pin: Admitted,
    headers: Vec<(String, String)>,
    next_id: u64,
    connect_timeout: Duration,
    tool_timeout: Duration,
    logs: std::sync::Arc<LogBuffer>,
    session_id: Option<String>,
    sse: Option<SseReader>,
    endpoint: Option<Admitted>,
    protocol_header: Option<String>,
}

impl HttpMcpClient {
    pub fn new(
        config: &McpServerConfig,
        headers: BTreeMap<String, String>,
        logs: std::sync::Arc<LogBuffer>,
    ) -> Result<Self, String> {
        let url = config
            .url
            .clone()
            .ok_or_else(|| format!("MCP server {} has no url", config.name))?;
        let target = parse_target(&url).map_err(|e| format!("MCP server {}: {e}", config.name))?;
        let pin = admit(&target, config.allow_private_network)
            .map_err(|e| format!("MCP server {}: {e}", config.name))?;
        let mode = if config.transport == "sse" {
            HttpMode::Sse
        } else {
            HttpMode::Streamable
        };
        Ok(Self {
            mode,
            pin,
            headers: headers.into_iter().collect(),
            next_id: 1,
            connect_timeout: Duration::from_secs_f64(config.connect_timeout_s.max(0.01)),
            tool_timeout: Duration::from_secs_f64(config.tool_timeout_s.max(0.01)),
            logs,
            session_id: None,
            sse: None,
            endpoint: None,
            protocol_header: None,
        })
    }

    pub fn initialize(&mut self) -> Result<Json, String> {
        if matches!(self.mode, HttpMode::Sse) {
            self.ensure_sse()?;
        }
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
        let version = super::version::negotiated(&result)?;
        if super::version::wants_header(&version) {
            self.protocol_header = Some(version);
        }
        self.notify("notifications/initialized", Json::object(vec![]))?;
        Ok(result)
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

    pub fn notify(&mut self, method: &str, params: Json) -> Result<(), String> {
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("method", Json::string(method)),
            ("params", params),
        ]);
        let endpoint = self.endpoint_url();
        let _ = self.post(&endpoint, &message, self.connect_timeout, false)?;
        Ok(())
    }

    fn request_with_timeout(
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
        if matches!(self.mode, HttpMode::Sse) {
            return self.sse_request(&message, id, timeout);
        }
        let pin = self.pin.clone();
        let (headers, body) = self.post(&pin, &message, timeout, true)?;
        capture_session(&mut self.session_id, &headers);
        if let Some(reply) = parse_response_body(&body, id as i64)? {
            return decode_reply(reply, method);
        }
        Err(format!(
            "MCP HTTP response for {method} had no matching result"
        ))
    }

    fn sse_request(&mut self, message: &Json, id: u64, timeout: Duration) -> Result<Json, String> {
        if self.endpoint.is_none() {
            self.ensure_sse()?;
        }
        let endpoint = self.endpoint_url();
        let (_, body) = self.post(&endpoint, message, timeout, false)?;
        if let Some(reply) = parse_response_body(&body, id as i64)? {
            return decode_reply(reply, "SSE request");
        }
        let reader = self
            .sse
            .as_mut()
            .ok_or_else(|| "SSE transport is not open".to_string())?;
        let reply = reader.response(id as i64, timeout)?;
        decode_reply(reply, "SSE request")
    }

    fn ensure_sse(&mut self) -> Result<(), String> {
        if self.sse.is_none() {
            let reader = SseReader::start(
                self.pin.clone(),
                self.headers.clone(),
                std::sync::Arc::clone(&self.logs),
            );
            self.sse = Some(reader);
        }
        if self.endpoint.is_none() {
            let reader = self.sse.as_mut().expect("sse reader");
            let endpoint = reader.wait_endpoint(self.connect_timeout)?;
            self.endpoint = Some(endpoint);
        }
        Ok(())
    }

    fn endpoint_url(&self) -> Admitted {
        self.endpoint.clone().unwrap_or_else(|| self.pin.clone())
    }

    fn post(
        &self,
        pin: &Admitted,
        message: &Json,
        timeout: Duration,
        capture: bool,
    ) -> Result<(Vec<(String, String)>, String), String> {
        let mut headers = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            (
                "Accept".to_string(),
                "application/json, text/event-stream".to_string(),
            ),
        ];
        headers.extend(self.headers.iter().cloned());
        if capture && let Some(session) = &self.session_id {
            headers.push(("Mcp-Session-Id".to_string(), session.clone()));
        }
        if let Some(version) = &self.protocol_header {
            headers.push(("MCP-Protocol-Version".to_string(), version.clone()));
        }
        let body = message.to_string();
        let result = http_post(pin, &headers, body.as_bytes(), timeout);
        match result {
            Ok((status, response_headers, response_body)) => {
                if !(200..=299).contains(&status) {
                    return Err(self.logs.redact(&format!(
                        "MCP HTTP {} for {}: {}",
                        status,
                        pin.target.origin.display(),
                        truncate(&response_body, 300)
                    )));
                }
                Ok((response_headers, response_body))
            }
            Err(error) => Err(self
                .logs
                .redact(&format!("MCP HTTP request failed: {error}"))),
        }
    }

    pub fn close(&mut self) {
        self.sse = None;
    }
}

fn decode_reply(reply: Json, method: &str) -> Result<Json, String> {
    if let Some(error) = reply.get("error") {
        let message = error
            .get("message")
            .and_then(Json::as_str)
            .unwrap_or("MCP error");
        return Err(format!("MCP {method} failed: {message}"));
    }
    Ok(reply.get("result").cloned().unwrap_or(Json::Null))
}

fn capture_session(into: &mut Option<String>, headers: &[(String, String)]) {
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("mcp-session-id") && !value.trim().is_empty() {
            *into = Some(value.trim().to_string());
        }
    }
}

fn parse_response_body(body: &str, expected_id: i64) -> Result<Option<Json>, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let value = json::parse(trimmed)
            .map_err(|error| format!("MCP HTTP body is not valid JSON: {error}"))?;
        return Ok(select_reply(value, expected_id));
    }
    let mut selected = None;
    for line in trimmed.lines() {
        let Some(data) = line.trim_start().strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        if let Ok(value) = json::parse(data)
            && let Some(reply) = select_reply(value, expected_id)
        {
            selected = Some(reply);
        }
    }
    Ok(selected)
}

fn select_reply(value: Json, expected_id: i64) -> Option<Json> {
    if let Json::Array(items) = value {
        return items
            .into_iter()
            .find(|item| item.get("id").and_then(Json::as_i64) == Some(expected_id));
    }
    (value.get("id").and_then(Json::as_i64) == Some(expected_id)).then_some(value)
}

fn truncate(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut cut = limit;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}
