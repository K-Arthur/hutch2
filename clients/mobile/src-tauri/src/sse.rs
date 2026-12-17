//! Incremental server-sent event parser for the C1 run stream.
//!
//! Chunk boundaries are arbitrary and multi-line `data:` fields are legal, so
//! the parser keeps partial state between lines and only dispatches on a
//! blank line. Comments (`:` keep-alives) and unknown fields are ignored.

/// One dispatched server-sent event with its joined data payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

/// Line-fed SSE parser that tolerates CRLF, comments and multi-line data.
#[derive(Debug, Default)]
pub struct SseParser {
    event: String,
    data_lines: Vec<String>,
}

impl SseParser {
    /// Feed one line without its trailing newline. Returns a complete event
    /// when a blank line closes the current block.
    pub fn push_line(&mut self, raw: &str) -> Option<SseEvent> {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            return None;
        }
        if let Some(value) = line.strip_prefix("event:") {
            self.event = value.trim_start().to_string();
            return None;
        }
        if let Some(value) = line.strip_prefix("data:") {
            let value = value.strip_prefix(' ').unwrap_or(value);
            self.data_lines.push(value.to_string());
        }
        None
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        let event = std::mem::take(&mut self.event);
        let data_lines = std::mem::take(&mut self.data_lines);
        if data_lines.is_empty() {
            return None;
        }
        let event = if event.is_empty() {
            "message".to_string()
        } else {
            event
        };
        Some(SseEvent {
            event,
            data: data_lines.join("\n"),
        })
    }
}

/// Split complete lines out of a byte buffer, keeping the trailing partial.
pub fn drain_lines(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
        let line = buffer.drain(..=position).collect::<Vec<u8>>();
        let line = String::from_utf8_lossy(&line[..line.len() - 1]).to_string();
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_state_and_record_events() {
        let mut parser = SseParser::default();
        assert_eq!(parser.push_line("event: state"), None);
        assert_eq!(parser.push_line("data: {\"state\":\"running\"}"), None);
        let event = parser.push_line("").expect("event");
        assert_eq!(event.event, "state");
        assert_eq!(event.data, "{\"state\":\"running\"}");
        assert_eq!(parser.push_line("event: record"), None);
        assert_eq!(parser.push_line("data: {\"seq\":1}"), None);
        let record = parser.push_line("").expect("record");
        assert_eq!(record.event, "record");
        assert_eq!(record.data, "{\"seq\":1}");
    }

    #[test]
    fn joins_multi_line_data_and_ignores_comments() {
        let mut parser = SseParser::default();
        parser.push_line(": ping");
        parser.push_line("event: record");
        parser.push_line("data: {\"a\":1,");
        parser.push_line("data: \"b\":2}");
        let event = parser.push_line("").expect("event");
        assert_eq!(event.data, "{\"a\":1,\n\"b\":2}");
        assert_eq!(parser.push_line(""), None);
        assert_eq!(parser.push_line("data:tail"), None);
        let unnamed = parser.push_line("").expect("unnamed event");
        assert_eq!(unnamed.event, "message");
        assert_eq!(unnamed.data, "tail");
    }

    #[test]
    fn drains_partial_lines_and_crlf() {
        let mut buffer = b"id: 7\nevent: stat".to_vec();
        let first = drain_lines(&mut buffer);
        assert_eq!(first, vec!["id: 7".to_string()]);
        assert_eq!(buffer, b"event: stat");
        buffer.extend_from_slice(b"e\r\ndata: ok\r\n\r\n");
        let rest = drain_lines(&mut buffer);
        assert_eq!(
            rest,
            vec![
                "event: state\r".to_string(),
                "data: ok\r".to_string(),
                "\r".to_string()
            ]
        );
        assert!(buffer.is_empty());
        let mut parser = SseParser::default();
        for line in rest {
            parser.push_line(&line);
        }
        assert_eq!(parser.push_line(""), None);
    }
}
