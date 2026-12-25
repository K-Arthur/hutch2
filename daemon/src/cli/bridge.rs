//! `hutch-daemon agent-bridge`: the stdio MCP server ZeroClaw starts for each
//! session. It only relays. Each JSON-RPC line from the agent goes to the
//! daemon, which decides what the agent may see and do.
//!
//! Its only credential is the bootstrap token in its environment (inherited
//! from ZeroClaw). The first message claims a session; every later message uses
//! the session token that came back, which names one run. The daemon token is
//! never read here.

use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

use hutch_daemon::agent_bridge::{self, APP_DATA_ENV, BOOTSTRAP_ENV};
use hutch_daemon::json::{self, Json};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// A call can wait for the person to decide, so a reply may take a long time.
const REPLY_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const RPC_PATH: &str = "/v1/agent-bridge/rpc";

pub fn run(_args: &[String]) -> Result<(), String> {
    let bootstrap = std::env::var(BOOTSTRAP_ENV)
        .map_err(|_| format!("{BOOTSTRAP_ENV} is not set; this command is started by the agent"))?;
    let app_data = std::env::var(APP_DATA_ENV)
        .map(PathBuf::from)
        .map_err(|_| format!("{APP_DATA_ENV} is not set; this command is started by the agent"))?;
    let mut session: Option<String> = None;
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("cannot read the agent: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let bearer = session.clone().unwrap_or_else(|| bootstrap.clone());
        if let Some(reply) = relay(&app_data, &bearer, &line, &mut session) {
            write_line(&reply)?;
        }
    }
    Ok(())
}

fn relay(
    app_data: &std::path::Path,
    bearer: &str,
    line: &str,
    session: &mut Option<String>,
) -> Option<String> {
    let id = json::parse(line)
        .ok()
        .and_then(|message| message.get("id").cloned());
    match post(app_data, bearer, line) {
        Ok((_, body)) if body.trim().is_empty() => None,
        Ok((_, body)) => Some(take_session(&body, session)),
        Err(message) => id.map(|id| failure(&id, &message)),
    }
}

/// The daemon hands the session token back inside the reply to `initialize`.
/// Keep it here and do not pass it on to the agent.
fn take_session(body: &str, session: &mut Option<String>) -> String {
    let Ok(Json::Object(mut fields)) = json::parse(body) else {
        return body.trim().to_string();
    };
    if let Some(position) = fields.iter().position(|(key, _)| key == "hutch_session") {
        let (_, value) = fields.remove(position);
        *session = value.as_str().map(str::to_string);
    }
    Json::Object(fields).to_string()
}

fn failure(id: &Json, message: &str) -> String {
    Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", id.clone()),
        (
            "error",
            Json::object(vec![
                ("code", Json::from(-32000)),
                ("message", Json::string(message)),
            ]),
        ),
    ])
    .to_string()
}

fn write_line(text: &str) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}")
        .and_then(|()| out.flush())
        .map_err(|error| format!("cannot write to the agent: {error}"))
}

fn post(app_data: &std::path::Path, bearer: &str, body: &str) -> Result<(u16, String), String> {
    let address = agent_bridge::read_address(app_data)?;
    let socket = resolve(&address)?;
    let mut stream = TcpStream::connect_timeout(&socket, CONNECT_TIMEOUT)
        .map_err(|error| format!("the Hutch daemon is not reachable at {address}: {error}"))?;
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "POST {RPC_PATH} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("cannot reach the Hutch daemon: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("the Hutch daemon did not answer: {error}"))?;
    parse_response(&response)
}

fn parse_response(response: &str) -> Result<(u16, String), String> {
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or("the Hutch daemon sent a reply that is not HTTP")?;
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    Ok((status, body))
}

fn resolve(address: &str) -> Result<SocketAddr, String> {
    address
        .to_socket_addrs()
        .map_err(|error| format!("bad daemon address {address}: {error}"))?
        .next()
        .ok_or_else(|| format!("bad daemon address {address}"))
}
