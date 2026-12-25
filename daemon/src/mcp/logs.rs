//! Bounded, scrubbed MCP stderr rings and registry log views.
//!
//! Raw secret values are never stored in the log buffer: every line passes
//! through `Redactor` before entering the bounded ring. Error strings and
//! tool output also use the same redactor.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::scrub::{REDACTED, SecretScrubber};

const MAX_LOG_LINES: usize = 200;
const MAX_LOG_LINE_BYTES: usize = 2048;
const MAX_LOG_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct Redactor {
    secrets: Vec<String>,
    scrubber: Option<Arc<SecretScrubber>>,
}

impl Redactor {
    pub fn new(secrets: Vec<String>, scrubber: Arc<SecretScrubber>) -> Self {
        Self::build(secrets, Some(scrubber))
    }

    pub fn plain(secrets: Vec<String>) -> Self {
        Self::build(secrets, None)
    }

    fn build(secrets: Vec<String>, scrubber: Option<Arc<SecretScrubber>>) -> Self {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect();
        secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));
        secrets.dedup();
        Self { secrets, scrubber }
    }

    pub fn redact(&self, text: &str) -> String {
        let mut out = match &self.scrubber {
            Some(scrubber) => scrubber.scrub_text(text),
            None => text.to_string(),
        };
        for secret in &self.secrets {
            if out.contains(secret) {
                out = out.replace(secret, REDACTED);
            }
        }
        out
    }
}

struct Ring {
    lines: VecDeque<String>,
    bytes: usize,
}

pub struct LogBuffer {
    ring: Mutex<Ring>,
    redactor: Redactor,
}

impl LogBuffer {
    pub fn new(redactor: Redactor) -> Arc<Self> {
        Arc::new(Self {
            ring: Mutex::new(Ring {
                lines: VecDeque::new(),
                bytes: 0,
            }),
            redactor,
        })
    }

    pub fn redact(&self, text: &str) -> String {
        self.redactor.redact(text)
    }

    pub fn push(&self, line: &str) {
        let cleaned = self.redactor.redact(line.trim_end_matches(['\r', '\n']));
        if cleaned.is_empty() {
            return;
        }
        let mut cleaned = cleaned;
        if cleaned.len() > MAX_LOG_LINE_BYTES {
            let mut cut = MAX_LOG_LINE_BYTES;
            while cut > 0 && !cleaned.is_char_boundary(cut) {
                cut -= 1;
            }
            cleaned.truncate(cut);
            cleaned.push_str("\n[truncated]");
        }
        let mut ring = self.ring.lock().unwrap_or_else(|p| p.into_inner());
        ring.bytes += cleaned.len() + 1;
        ring.lines.push_back(cleaned);
        while ring.lines.len() > MAX_LOG_LINES || ring.bytes > MAX_LOG_BYTES {
            let Some(old) = ring.lines.pop_front() else {
                break;
            };
            ring.bytes = ring.bytes.saturating_sub(old.len() + 1);
        }
    }

    pub fn tail(&self, limit: usize) -> Vec<String> {
        let ring = self.ring.lock().unwrap_or_else(|p| p.into_inner());
        let skip = ring.lines.len().saturating_sub(limit);
        ring.lines.iter().skip(skip).cloned().collect()
    }

    pub fn text(&self) -> String {
        self.tail(MAX_LOG_LINES).join("\n")
    }
}

pub fn scrub_result_text(redactor: &Redactor, text: String) -> String {
    redactor.redact(&text)
}
