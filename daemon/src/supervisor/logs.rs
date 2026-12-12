use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::time::now_rfc3339;

pub struct LogFile {
    path: PathBuf,
    file: Mutex<File>,
}

impl LogFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            file: Mutex::new(file),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn note(&self, message: &str) {
        self.write("supervisor", message);
    }

    pub fn line(&self, stream: &str, line: &str) {
        self.write(stream, line);
    }

    fn write(&self, stream: &str, message: &str) {
        let mut file = match self.file.lock() {
            Ok(file) => file,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Err(error) = writeln!(file, "{} {stream} | {message}", now_rfc3339()) {
            eprintln!("hutch supervisor: cannot write log: {error}");
            return;
        }
        let _ = file.flush();
    }

    pub fn tail(&self, lines: usize) -> Vec<String> {
        if lines == 0 {
            return Vec::new();
        }
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(_) => return Vec::new(),
        };
        let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        let window = 16 * 1024;
        let start = length.saturating_sub(window);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
        let mut buffer = Vec::new();
        if file.read_to_end(&mut buffer).is_err() {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&buffer);
        let all: Vec<&str> = text.lines().collect();
        let start = all.len().saturating_sub(lines);
        all[start..].iter().map(|line| line.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_tails() {
        let path = std::env::temp_dir().join(format!(
            "hutch-log-{}-{}.log",
            std::process::id(),
            super::super::time::unix_millis()
        ));
        let log = LogFile::open(&path).expect("open");
        log.note("start");
        log.line("err", "boom");
        let tail = log.tail(2);
        assert_eq!(tail.len(), 2);
        assert!(tail[0].contains("start"));
        assert!(tail[1].contains("boom"));
        let _ = std::fs::remove_file(path);
    }
}
