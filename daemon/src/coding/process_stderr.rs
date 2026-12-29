//! Bounded, secret-scrubbed engine stderr capture.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::scrub::SecretScrubber;

const MAX_STDERR_BYTES: usize = 64 * 1024;

pub(crate) fn spawn_stderr(
    stderr: std::process::ChildStderr,
    path: PathBuf,
    scrubber: Arc<SecretScrubber>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let mut reader = BufReader::new(stderr);
        let mut written = 0usize;
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if written >= MAX_STDERR_BYTES {
                continue;
            }
            let text = String::from_utf8_lossy(&line);
            let clean = scrubber.scrub_text(&text);
            if let Some(file) = file.as_mut() {
                let take = clean.len().min(MAX_STDERR_BYTES - written);
                let _ = file.write_all(&clean.as_bytes()[..take]);
                written += take;
            }
        }
    })
}
