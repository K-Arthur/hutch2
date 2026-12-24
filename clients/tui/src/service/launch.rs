use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::model::Problem;

const LISTENING_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn read_listening_port(child: &mut Child) -> Result<u16, Problem> {
    let Some(stdout) = child.stdout.take() else {
        return Err(Problem::new(
            0,
            "spawn_failed",
            "the daemon service has no stdout",
        ));
    };
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let result = reader.read_line(&mut line).map(|_| line);
        let _ = sender.send(result);
    });
    let line = match receiver.recv_timeout(LISTENING_TIMEOUT) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            return Err(Problem::new(
                0,
                "spawn_failed",
                format!("cannot read the daemon handshake: {error}"),
            ));
        }
        Err(_) => {
            return Err(Problem::new(
                0,
                "spawn_failed",
                "the daemon service did not start in time",
            ));
        }
    };
    let value: Value = serde_json::from_str(line.trim())
        .map_err(|error| Problem::new(0, "spawn_failed", format!("no listening line: {error}")))?;
    if value.get("event").and_then(Value::as_str) != Some("listening") {
        return Err(Problem::new(
            0,
            "spawn_failed",
            format!("unexpected handshake: {}", line.trim()),
        ));
    }
    let port = value
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .ok_or_else(|| Problem::new(0, "spawn_failed", "the daemon service reported no port"))?;
    Ok(port)
}

pub(super) fn read_stderr(child: &mut Child) -> String {
    let Some(stderr) = child.stderr.take() else {
        return String::new();
    };
    let mut text = String::new();
    let mut reader = BufReader::new(stderr);
    let _ = reader.read_to_string(&mut text);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines
        .iter()
        .rev()
        .take(8)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("; ")
        .chars()
        .take(1000)
        .collect()
}
