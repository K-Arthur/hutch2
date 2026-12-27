//! `hutch-daemon handoff`: asks the running daemon to hand work from a
//! conversation to an agent, through `POST /v1/conversations/{id}/handoff`.
//!
//! The job then runs like any other turn, through the engine with the
//! agent's tools, workspace and policy. The older `--chat FILE` form called
//! the provider directly with no tools or policy loop and is gone.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use hutch_daemon::json::{self, Json};

use super::options::Options;

const HELP: &str = "hutch-daemon handoff

  --conversation ID --agent ID --task TEXT [--item MESSAGE_ID ...]
        [--app-data PATH] [--token TOKEN]
      Hand the task to the agent in a new job conversation that carries only
      the named messages of the conversation. Needs the daemon running; prints
      the job conversation, its first turn and what was handed over as JSON.";

const TIMEOUT: Duration = Duration::from_secs(30);

pub fn run(args: &[String]) -> Result<(), String> {
    if args
        .first()
        .is_some_and(|value| matches!(value.as_str(), "help" | "--help" | "-h"))
    {
        println!("{HELP}");
        return Ok(());
    }
    let options = Options::parse(args)?;
    if options.value("chat").is_some() {
        return Err("--chat is gone: hand-offs now run through the daemon. Pass --conversation ID and the message ids to carry as --item".to_string());
    }
    let app_data = options.app_data()?;
    let conversation = options
        .value("conversation")
        .ok_or("--conversation is required")?;
    let body = Json::object(vec![
        (
            "agent_id",
            Json::string(options.value("agent").ok_or("--agent is required")?),
        ),
        (
            "task",
            Json::string(options.value("task").ok_or("--task is required")?),
        ),
        (
            "item_ids",
            Json::Array(
                options
                    .values("item")
                    .into_iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
    ]);
    let address = hutch_daemon::agent_bridge::read_address(&app_data)
        .map_err(|error| format!("the Hutch daemon is not running: {error}"))?;
    let token = hutch_daemon::channel::resolve_token(options.value("token"), &app_data)
        .map_err(|error| format!("cannot read the daemon token: {error}"))?;
    let path = format!("/v1/conversations/{conversation}/handoff");
    let (status, reply) = post(&address, &token, &path, &body.to_string())?;
    if status != 202 {
        return Err(format!(
            "the daemon refused the hand-off ({status}): {reply}"
        ));
    }
    let value =
        json::parse(&reply).map_err(|error| format!("the daemon sent bad JSON: {error}"))?;
    println!("{value}");
    Ok(())
}

fn post(address: &str, token: &str, path: &str, body: &str) -> Result<(u16, String), String> {
    let socket = address
        .to_socket_addrs()
        .map_err(|error| format!("bad daemon address {address}: {error}"))?
        .next()
        .ok_or_else(|| format!("bad daemon address {address}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, TIMEOUT)
        .map_err(|error| format!("the Hutch daemon is not reachable at {address}: {error}"))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    let key = format!(
        "cli-handoff-{}-{}",
        std::process::id(),
        hutch_daemon::time::unix_millis()
    );
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("cannot reach the Hutch daemon: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("the Hutch daemon did not answer: {error}"))?;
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
