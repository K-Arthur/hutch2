use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::channel::DaemonClient;
use crate::model::Problem;

#[derive(Clone, Debug, PartialEq)]
pub enum SseEvent {
    Record(Value),
    State(Value),
    Voice { name: String, data: Value },
    Media { name: String, data: Value },
}

pub fn open_run_stream(
    client: &DaemonClient,
    run_id: &str,
    after: u32,
    timeout: Duration,
) -> Result<std::net::TcpStream, Problem> {
    client.connect_stream(&format!("/v1/runs/{run_id}/events?after={after}"), timeout)
}

pub fn pump_events<R: Read>(
    reader: &mut R,
    stop: &AtomicBool,
    on_event: &mut dyn FnMut(SseEvent),
) -> Result<(), String> {
    let mut buffer = Vec::new();
    let mut event_name = String::new();
    let mut data_lines: Vec<String> = Vec::new();
    let mut chunk = [0u8; 512];
    while !stop.load(Ordering::SeqCst) {
        let read = match reader.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        buffer.extend_from_slice(&chunk[..read]);
        while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
            let mut line_bytes: Vec<u8> = buffer.drain(..=position).collect();
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes).to_string();
            if line.is_empty() {
                if let Some(event) = dispatch(&event_name, &data_lines) {
                    on_event(event);
                }
                event_name.clear();
                data_lines.clear();
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("event:") {
                event_name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.trim_start().to_string());
            }
        }
    }
    Ok(())
}

fn dispatch(name: &str, lines: &[String]) -> Option<SseEvent> {
    if lines.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(&lines.join("\n")).ok()?;
    match name {
        "record" => Some(SseEvent::Record(value)),
        "state" => Some(SseEvent::State(value)),
        other if other.starts_with("voice.") => Some(SseEvent::Voice {
            name: other.to_string(),
            data: value,
        }),
        other if other.starts_with("media.") => Some(SseEvent::Media {
            name: other.to_string(),
            data: value,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_record_state_and_keepalive_frames() {
        let payload = concat!(
            ": ping\n\n",
            "id: 4\nevent: record\ndata: {\"run_seq\":1}\n\n",
            "event: state\ndata: {\"state\":\"running\"}\n\n"
        );
        let mut cursor = std::io::Cursor::new(payload.as_bytes());
        let stop = AtomicBool::new(false);
        let mut events = Vec::new();
        let result = pump_events(&mut cursor, &stop, &mut |event| events.push(event));
        assert!(result.is_ok());
        assert_eq!(events.len(), 2);
        match &events[0] {
            SseEvent::Record(value) => assert_eq!(value.get("run_seq"), Some(&Value::from(1))),
            _ => panic!("expected record event"),
        }
        match &events[1] {
            SseEvent::State(value) => {
                assert_eq!(value.get("state").and_then(Value::as_str), Some("running"))
            }
            _ => panic!("expected state event"),
        }
    }
}
