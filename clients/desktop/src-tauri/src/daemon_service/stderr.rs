use std::io::{BufReader, Read};
use std::process::Child;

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
    let tail = lines
        .iter()
        .rev()
        .take(8)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("; ");
    tail.chars().take(1000).collect()
}

pub(super) fn with_stderr(error: String, detail: &str) -> String {
    if detail.is_empty() {
        error
    } else {
        format!("{error}: {detail}")
    }
}
