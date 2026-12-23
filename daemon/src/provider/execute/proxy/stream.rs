//! Forwards provider SSE chunks to the loopback caller as they arrive.
//!
//! Chunks before the first visible text delta are held so a provider error,
//! silent completion or invalid tool-call response can still fail or retry
//! before the proxy commits a 200 response. Once a text/reasoning delta is
//! seen the held bytes and every later chunk stream directly to the caller.

use std::cell::Cell;

use crate::json::Json;

pub(super) struct StreamForwarder<'a> {
    emit: &'a mut dyn FnMut(&[u8]) -> Result<(), String>,
    emitted: &'a Cell<bool>,
    status_ok: bool,
    started: bool,
    held: Vec<u8>,
    line: Vec<u8>,
    error: Option<String>,
}

impl<'a> StreamForwarder<'a> {
    pub(super) fn new(
        emit: &'a mut dyn FnMut(&[u8]) -> Result<(), String>,
        emitted: &'a Cell<bool>,
    ) -> Self {
        Self {
            emit,
            emitted,
            status_ok: false,
            started: false,
            held: Vec::new(),
            line: Vec::new(),
            error: None,
        }
    }

    pub(super) fn on_event(&mut self, status: Option<u16>, bytes: &[u8]) {
        if self.error.is_some() {
            return;
        }
        if let Some(status) = status {
            self.status_ok = (200..300).contains(&status);
            return;
        }
        if !self.status_ok || bytes.is_empty() {
            return;
        }
        if self.started {
            self.forward(bytes);
            return;
        }
        self.held.extend_from_slice(bytes);
        if self.scan_content(bytes) {
            let held = std::mem::take(&mut self.held);
            self.started = true;
            self.forward(&held);
        }
    }

    pub(super) fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    fn forward(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || self.error.is_some() {
            return;
        }
        self.emitted.set(true);
        if let Err(error) = (self.emit)(bytes) {
            self.error = Some(error);
        }
    }

    fn scan_content(&mut self, bytes: &[u8]) -> bool {
        let mut found = false;
        for byte in bytes {
            if *byte == b'\n' {
                if let Some(line) = trim_line(&self.line)
                    && line_has_content(line)
                {
                    found = true;
                }
                self.line.clear();
            } else {
                self.line.push(*byte);
            }
        }
        found
    }
}

fn trim_line(line: &[u8]) -> Option<&[u8]> {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    line.strip_prefix(b"data:").map(trim_bytes)
}

fn trim_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first()
        && first.is_ascii_whitespace()
    {
        bytes = rest;
    }
    while let Some((last, rest)) = bytes.split_last()
        && last.is_ascii_whitespace()
    {
        bytes = rest;
    }
    bytes
}

fn line_has_content(line: &[u8]) -> bool {
    let text = String::from_utf8_lossy(line);
    if text.is_empty() || text == "[DONE]" {
        return false;
    }
    let Ok(chunk) = crate::json::parse(&text) else {
        return false;
    };
    chunk_has_content(&chunk)
}

fn chunk_has_content(chunk: &Json) -> bool {
    let Some(choices) = chunk.get("choices").and_then(Json::as_array) else {
        return false;
    };
    choices.iter().any(|choice| {
        let delta = choice.get("delta").or_else(|| choice.get("message"));
        let Some(delta) = delta else {
            return false;
        };
        ["content", "reasoning_content", "reasoning"]
            .iter()
            .any(|key| {
                delta
                    .get(key)
                    .and_then(Json::as_str)
                    .is_some_and(|text| !text.is_empty())
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_until_visible_content_and_ignores_error_statuses() {
        let emitted = Cell::new(false);
        let seen = std::cell::RefCell::new(Vec::<String>::new());
        let mut emit = |bytes: &[u8]| {
            seen.borrow_mut()
                .push(String::from_utf8_lossy(bytes).into_owned());
            Ok(())
        };
        let mut forwarder = StreamForwarder::new(&mut emit, &emitted);
        forwarder.on_event(Some(200), &[]);
        forwarder.on_event(
            None,
            b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
        );
        assert!(!emitted.get(), "role chunk must not start the response");
        forwarder.on_event(
            None,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
        );
        assert!(emitted.get());
        assert_eq!(seen.borrow().len(), 1);
        assert!(seen.borrow()[0].contains("\"content\":\"hi\""));
        let mut forwarder = StreamForwarder::new(&mut emit, &emitted);
        forwarder.on_event(Some(429), &[]);
        forwarder.on_event(
            None,
            b"data: {\"choices\":[{\"delta\":{\"content\":\"err\"}}]}\n\n",
        );
        assert!(forwarder.take_error().is_none());
    }
}
