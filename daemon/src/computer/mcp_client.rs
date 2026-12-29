//! A line-delimited JSON-RPC client for one agent-browser `mcp` child over
//! its stdio. Every read has a deadline, so a stuck child fails the call
//! instead of holding the run.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::json::{self, Json};

const PROTOCOL: &str = "2025-06-18";
/// The largest line a child may send; a page snapshot stays well below.
const MAX_LINE: usize = 4 * 1024 * 1024;

pub struct McpClient {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    pub fn start(mut child: Child, timeout: Duration) -> Result<Self, String> {
        let stdin = child.stdin.take().ok_or("the child has no stdin")?;
        let stdout = child.stdout.take().ok_or("the child has no stdout")?;
        let (sender, lines) = mpsc::channel();
        std::thread::Builder::new()
            .name("hutch-computer-mcp".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if line.len() > MAX_LINE => break,
                        Ok(_) => {
                            if sender.send(line).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|error| format!("cannot read the browser backend: {error}"))?;
        let mut client = Self {
            child,
            stdin,
            lines,
            next_id: 0,
        };
        let params = Json::object(vec![
            ("protocolVersion", Json::string(PROTOCOL)),
            ("capabilities", Json::object(vec![])),
            (
                "clientInfo",
                Json::object(vec![
                    ("name", Json::string("hutch")),
                    ("version", Json::string("1")),
                ]),
            ),
        ]);
        client.request("initialize", params, timeout)?;
        client.notify("notifications/initialized")?;
        Ok(client)
    }

    fn notify(&mut self, method: &str) -> Result<(), String> {
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("method", Json::string(method)),
        ]);
        self.write(&message)
    }

    fn write(&mut self, message: &Json) -> Result<(), String> {
        writeln!(self.stdin, "{message}")
            .and_then(|()| self.stdin.flush())
            .map_err(|error| format!("the browser backend stopped taking requests: {error}"))
    }

    pub fn request(
        &mut self,
        method: &str,
        params: Json,
        timeout: Duration,
    ) -> Result<Json, String> {
        self.next_id += 1;
        let id = self.next_id;
        let message = Json::object(vec![
            ("jsonrpc", Json::string("2.0")),
            ("id", Json::from(id)),
            ("method", Json::string(method)),
            ("params", params),
        ]);
        self.write(&message)?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = match self.lines.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "the browser backend did not answer {method} in time"
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("the browser backend exited".to_string());
                }
            };
            // A line that does not parse may be this call's answer, so it
            // fails the call rather than leaving it to run out of time.
            let reply = json::parse(line.trim()).map_err(|error| {
                format!("the browser backend sent a reply Hutch cannot read ({error})")
            })?;
            if reply.get("id").and_then(Json::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Err(format!("the browser backend refused {method}: {error}"));
            }
            return Ok(reply.get("result").cloned().unwrap_or(Json::Null));
        }
    }

    /// One tool call. A tool-level error (`isError`) comes back as `Err` with
    /// the tool's own message.
    pub fn call_tool(
        &mut self,
        name: &str,
        arguments: Json,
        timeout: Duration,
    ) -> Result<Json, String> {
        let params = Json::object(vec![("name", Json::string(name)), ("arguments", arguments)]);
        let result = self
            .request("tools/call", params, timeout)
            .map_err(|error| error.replace("tools/call", name))?;
        if result.get("isError").and_then(Json::as_bool) == Some(true) {
            let text =
                first_text(&result).unwrap_or_else(|| "the browser action failed".to_string());
            return Err(text);
        }
        Ok(result)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn first_text(result: &Json) -> Option<String> {
    result
        .get("content")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .find_map(|item| item.get("text").and_then(Json::as_str))
        })
        .map(str::to_string)
}

/// `structuredContent.response.data` of an agent-browser tool result.
pub fn data(result: &Json) -> Option<&Json> {
    result
        .get("structuredContent")
        .and_then(|value| value.get("response"))
        .and_then(|value| value.get("data"))
}
