use std::io::{self, BufReader, Read, Write};
use std::process::{Child, ChildStderr};
use std::thread::{self, JoinHandle};

pub(super) fn read_stderr(child: &mut Child) -> String {
    let Some(stderr) = child.stderr.take() else {
        return String::new();
    };
    // Bytes, not text: one byte that is not UTF-8 must not discard the whole
    // message.
    let mut bytes = Vec::new();
    let _ = BufReader::new(stderr).read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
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

/// Keep reading the engine's stderr until it closes, and pass it on to the
/// desktop's own stderr as an inherited pipe would have. If nobody reads, the
/// pipe fills and the engine blocks; if the read end is dropped, the engine's
/// next `eprintln!` fails and panics.
pub(super) fn drain(stderr: ChildStderr) -> JoinHandle<()> {
    thread::spawn(move || pump(stderr, io::stderr()))
}

/// Copy bytes from `source` to `out` until `source` ends. Bytes, not lines:
/// output that is not valid UTF-8 must not end the loop. A destination that
/// cannot be written (a closed terminal) is ignored, because the reading must
/// go on regardless.
fn pump(mut source: impl Read, mut out: impl Write) {
    let mut buffer = [0u8; 4096];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => {
                let _ = out.write_all(&buffer[..count]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod pump_tests {
    use super::pump;
    use std::io::{self, Write};

    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn forwards_every_byte_including_invalid_utf8() {
        let input: Vec<u8> = b"first\nbad\xff\xfeline\nlast\n".to_vec();
        let mut out = Vec::new();
        pump(&input[..], &mut out);
        assert_eq!(out, input);
    }

    #[test]
    fn a_closed_destination_does_not_stop_the_reading() {
        // If the reader gave up, the engine's next eprintln! would fail on a
        // closed pipe. Reading must continue even when nobody can be told.
        struct Counting<'a>(&'a [u8], usize);
        impl io::Read for Counting<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let count = self.0.len().min(buffer.len()).min(7);
                buffer[..count].copy_from_slice(&self.0[..count]);
                self.0 = &self.0[count..];
                self.1 += count;
                Ok(count)
            }
        }
        let data = vec![b'x'; 5000];
        let mut reader = Counting(&data, 0);
        pump(&mut reader, Broken);
        assert_eq!(reader.1, 5000, "the whole stream was still read");
    }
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
        let stderr = child.stderr.take().expect("stderr");
        let reader = thread::spawn(move || pump(stderr, io::sink()));
        let status = child.wait().expect("wait");
        reader.join().expect("drain thread");
        assert!(
            status.success(),
            "the child was killed writing to stderr: {status:?}"
        );
    }

    #[test]
    fn a_start_failure_message_survives_invalid_utf8_before_it() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("printf 'bad\\377byte\\nengine start failed: no such file\\n' >&2; exit 1")
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh");
        let detail = read_stderr(&mut child);
        child.wait().expect("wait");
        assert!(
            detail.contains("engine start failed: no such file"),
            "{detail:?}"
        );
    }
}
