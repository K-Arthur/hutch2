use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::preview::manager::Opened;
use crate::preview::{ChangeSink, PreviewManager};

mod manager;
mod media_range;
mod paths;
mod protocol;
mod qc_frame;
mod server;
mod watch;

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) struct Fixture {
    pub root: PathBuf,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
}

impl Fixture {
    pub fn new(name: &str) -> Self {
        let suffix = COUNTER.fetch_add(1, Ordering::SeqCst);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "hutch-preview-{name}-{}-{stamp}-{suffix}",
            std::process::id()
        ));
        let app_data = root.join("app-data");
        let workspace = root.join("workspace");
        fs::create_dir_all(&app_data).expect("app-data");
        fs::create_dir_all(&workspace).expect("workspace");
        let fixture = Self {
            root,
            app_data,
            workspace,
        };
        fixture.write_policy();
        fixture
    }

    fn write_policy(&self) {
        let directory = self.app_data.join("policy");
        fs::create_dir_all(&directory).expect("policy dir");
        let document = json!({
            "policy_version": "1.1.0",
            "workspace": self.workspace.to_string_lossy(),
        });
        fs::write(
            directory.join("policy.json"),
            serde_json::to_string(&document).expect("policy"),
        )
        .expect("write policy");
    }

    pub fn write(&self, relative: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.workspace.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(&path, contents).expect("write fixture");
        path
    }

    pub fn attach(&self, id: &str, name: &str, path: &Path) {
        let directory = self.app_data.join("attachments");
        fs::create_dir_all(&directory).expect("attachments dir");
        let index = directory.join("attachments.json");
        let mut entries: Vec<serde_json::Value> = fs::read_to_string(&index)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        entries.retain(|entry| entry["file"]["id"] != id);
        entries.push(json!({
            "file": { "id": id, "name": name },
            "path": path.to_string_lossy(),
        }));
        fs::write(index, serde_json::to_string(&entries).expect("index")).expect("write index");
    }

    pub fn open(&self, manager: &PreviewManager, id: &str) -> Opened {
        manager
            .open(&self.app_data, id, Arc::new(|_, _, _| {}))
            .expect("preview opens")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(super) struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub head: String,
}

impl HttpResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map(String::as_str).unwrap_or("")
    }
}

pub(super) fn request(port: u16, method: &str, target: &str) -> HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect preview server");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    let raw = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).expect("write request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("read response");
    parse_response(&bytes)
}

pub(super) fn parse_response(bytes: &[u8]) -> HttpResponse {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response head terminator");
    let head = String::from_utf8_lossy(&bytes[..split]).to_string();
    let body = bytes[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("status code");
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    HttpResponse {
        status,
        headers,
        body,
        head,
    }
}

pub(super) fn open_port(port: u16, opened: &Opened) -> (u16, String) {
    let prefix = format!("http://127.0.0.1:{port}");
    let target = opened
        .url
        .strip_prefix(&prefix)
        .expect("preview url on loopback")
        .to_string();
    (port, target)
}

pub(super) fn port_of(opened: &Opened) -> u16 {
    let rest = opened
        .url
        .strip_prefix("http://127.0.0.1:")
        .expect("loopback url");
    rest.split('/').next().unwrap().parse().expect("port")
}

pub(super) type SinkEvent = (String, Vec<String>, Vec<String>);
pub(super) type SinkReceiver = Receiver<SinkEvent>;

pub(super) fn channel_sink() -> (ChangeSink, SinkReceiver) {
    let (sender, receiver) = mpsc::channel();
    let sink: ChangeSink = Arc::new(move |id, changed, missing| {
        let _ = sender.send((id.to_string(), changed.to_vec(), missing.to_vec()));
    });
    (sink, receiver)
}
