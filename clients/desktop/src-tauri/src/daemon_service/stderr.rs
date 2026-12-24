use std::io::{self, BufReader, Read};
use std::process::{Child, ChildStderr};
use std::thread::{self, JoinHandle};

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

/// Keep reading the engine's stderr until it closes. If nobody reads, the pipe
/// fills and the engine blocks; if the read end is dropped, the engine's next
/// `eprintln!` fails and panics.
pub(super) fn drain(stderr: ChildStderr) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut stderr = stderr;
        // Bytes, not lines: output that is not valid UTF-8 must not end the loop.
        let _ = io::copy(&mut stderr, &mut io::sink());
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn invalid_utf8_on_stderr_does_not_close_the_pipe() {
        // Bad bytes first, then far more than a pipe buffer holds. If the
        // reader gave up at the bad bytes the child would die of SIGPIPE.
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("printf 'bad\\377line\\n' >&2; head -c 300000 /dev/zero | tr '\\0' 'x' >&2; echo done >&2")
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh");
        let reader = drain(child.stderr.take().expect("stderr"));
        let status = child.wait().expect("wait");
        reader.join().expect("drain thread");
        assert!(
            status.success(),
            "the child was killed writing to stderr: {status:?}"
        );
    }
}
