//! Reading a transcript that another handle may be appending to.
//!
//! The daemon keeps one `Store` handle and appends with a single `write_all`
//! per record. A CLI command, a client tool or a test can open a second handle
//! on the same file. On Linux a read that lands in the middle of an append can
//! see the file size grow page by page, so it ends in a half-written record,
//! sometimes in the middle of a UTF-8 character. That is a write in flight, not
//! damage. A tail that is still incomplete after the wait is real damage (a
//! crash mid-record) and is handed back as it is, so the caller reports it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::thread;
use std::time::Duration;

use super::StoreError;

const STEP: Duration = Duration::from_millis(10);
const STEPS: usize = 20;

pub(super) fn read_settled(file: &mut File, path: &Path) -> Result<String, StoreError> {
    read_settled_with(file, path, STEPS, STEP)
}

fn read_settled_with(
    file: &mut File,
    path: &Path,
    steps: usize,
    step: Duration,
) -> Result<String, StoreError> {
    let mut bytes = Vec::new();
    for attempt in 0..=steps {
        bytes.clear();
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.read_to_end(&mut bytes))
            .map_err(|source| read_error(path, source))?;
        if bytes.last().is_none_or(|last| *last == b'\n') || attempt == steps {
            break;
        }
        thread::sleep(step);
    }
    String::from_utf8(bytes).map_err(|error| {
        read_error(
            path,
            io::Error::new(io::ErrorKind::InvalidData, error.utf8_error()),
        )
    })
}

fn read_error(path: &Path, source: io::Error) -> StoreError {
    StoreError::Io {
        context: format!("read {}", path.display()),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::sync::mpsc;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hutch-settle-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(&dir).expect("dir");
        dir.join("transcript.jsonl")
    }

    fn reader(path: &Path) -> File {
        OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)
            .expect("open")
    }

    /// How long a test reader may wait for a write in flight. The reader returns
    /// the moment the record is complete, so a large budget costs nothing when
    /// the writer is on time and keeps a slow machine from failing the test.
    const PATIENT_STEPS: usize = 500;

    fn read_patiently(path: &Path) -> String {
        read_settled_with(&mut reader(path), path, PATIENT_STEPS, STEP).expect("read")
    }

    #[test]
    fn the_real_reader_waits_its_budget_for_a_tail_that_never_completes() {
        // The production wrapper, not the patient one: a damaged tail is waited
        // out for STEPS sleeps of STEP, then handed back. A sleep never ends
        // early, so the lower bound holds however loaded the machine is.
        let path = scratch("real-budget");
        // No brace in the text: the limit script counts them even in strings.
        std::fs::write(&path, "one\ntwo-cut-off").expect("seed");
        let started = std::time::Instant::now();
        let text = read_settled(&mut reader(&path), &path).expect("read");
        assert_eq!(text, "one\ntwo-cut-off");
        assert!(
            started.elapsed() >= Duration::from_millis(150),
            "it gave up after {:?}",
            started.elapsed()
        );
    }

    /// Append `first`, tell the reader, wait, then append `rest`.
    fn slow_append(path: &Path, first: &'static [u8], rest: &'static [u8]) -> mpsc::Receiver<()> {
        let (sender, receiver) = mpsc::channel();
        let path = path.to_path_buf();
        thread::spawn(move || {
            let mut file = OpenOptions::new().append(true).open(&path).expect("append");
            file.write_all(first).expect("first half");
            sender.send(()).expect("signal");
            thread::sleep(Duration::from_millis(60));
            file.write_all(rest).expect("second half");
        });
        receiver
    }

    #[test]
    fn waits_for_an_append_that_is_in_flight() {
        let path = scratch("inflight");
        std::fs::write(&path, "one\n").expect("seed");
        let started = slow_append(&path, b"two-first-half", b"-second-half\n");
        started.recv().expect("first half written");
        let text = read_patiently(&path);
        assert_eq!(text, "one\ntwo-first-half-second-half\n");
    }

    #[test]
    fn waits_when_the_write_stops_inside_a_character() {
        let path = scratch("utf8");
        std::fs::write(&path, "").expect("seed");
        let started = slow_append(&path, b"caf\xc3", b"\xa9\n");
        started.recv().expect("first byte written");
        let text = read_patiently(&path);
        assert_eq!(text, "caf\u{e9}\n");
    }

    #[test]
    fn a_tail_that_never_completes_is_returned_as_it_is() {
        let path = scratch("damaged");
        std::fs::write(&path, "one\n{\"broken").expect("seed");
        let text = read_settled_with(&mut reader(&path), &path, 3, Duration::from_millis(1))
            .expect("read");
        assert_eq!(text, "one\n{\"broken");
    }

    #[test]
    fn an_empty_or_complete_file_does_not_wait() {
        let path = scratch("complete");
        // A wait would take 3 seconds per step, so any wait at all shows.
        let slow = Duration::from_secs(3);
        let started = std::time::Instant::now();
        let empty = read_settled_with(&mut reader(&path), &path, 3, slow).expect("empty");
        assert_eq!(empty, "");
        std::fs::write(&path, "one\ntwo\n").expect("seed");
        let complete = read_settled_with(&mut reader(&path), &path, 3, slow).expect("complete");
        assert_eq!(complete, "one\ntwo\n");
        assert!(started.elapsed() < Duration::from_secs(2), "it waited");
    }
}
