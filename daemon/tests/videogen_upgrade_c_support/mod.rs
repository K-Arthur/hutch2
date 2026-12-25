#![allow(dead_code)]

pub mod replies;

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use hutch_daemon::provider::credentials::{
    CredentialStore, SecretAction, SecretReply, SecretRequest,
};
use hutch_daemon::provider::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport};
use hutch_daemon::studio::videogen::{
    PollClock, VideoGenMode, VideoGenRequest, VideoGenResolution, VideoGenStage,
};

#[derive(Default)]
pub struct FakeCredentials {
    keys: Mutex<HashMap<String, String>>,
}

impl FakeCredentials {
    pub fn with_key(reference: &str, secret: &str) -> Arc<Self> {
        let store = Self::default();
        store
            .keys
            .lock()
            .expect("lock")
            .insert(reference.to_string(), secret.to_string());
        Arc::new(store)
    }
}

impl CredentialStore for FakeCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let mut keys = self.keys.lock().expect("lock");
        let reference = request.reference().to_string();
        match request.action() {
            SecretAction::Resolve => keys
                .get(&reference)
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| format!("missing key {reference}")),
            SecretAction::Store => {
                keys.insert(reference, request.secret().unwrap_or("").to_string());
                Ok(SecretReply::Stored)
            }
            SecretAction::Remove => Ok(SecretReply::Removed(keys.remove(&reference).is_some())),
            SecretAction::Present => Ok(SecretReply::Present(keys.contains_key(&reference))),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RecordedCall {
    pub method: String,
    pub url: String,
    pub body: String,
}

#[derive(Clone, Debug)]
pub enum MockReply {
    Json {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    Bytes {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
}

impl MockReply {
    pub fn json(status: u16, body: Json) -> Self {
        Self::Json {
            status,
            headers: Vec::new(),
            body: body.to_string(),
        }
    }

    pub fn json_headers(status: u16, headers: Vec<(&str, &str)>, body: Json) -> Self {
        Self::Json {
            status,
            headers: headers
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.to_string(),
        }
    }

    pub fn bytes(status: u16, bytes: &[u8]) -> Self {
        Self::Bytes {
            status,
            headers: vec![("content-type".to_string(), "video/mp4".to_string())],
            body: bytes.to_vec(),
        }
    }
}

#[derive(Default)]
pub struct MockHttp {
    queue: Mutex<VecDeque<MockReply>>,
    calls: Mutex<Vec<RecordedCall>>,
}

impl MockHttp {
    pub fn new(replies: Vec<MockReply>) -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::new(VecDeque::from(replies)),
            calls: Mutex::new(Vec::new()),
        })
    }

    pub fn push(&self, reply: MockReply) {
        self.queue.lock().expect("lock").push_back(reply);
    }

    pub fn calls(&self) -> Vec<RecordedCall> {
        self.calls.lock().expect("lock").clone()
    }

    pub fn call_count(&self) -> usize {
        self.calls.lock().expect("lock").len()
    }

    fn next_reply(&self, method: &str, url: &str, body: String) -> MockReply {
        self.calls.lock().expect("lock").push(RecordedCall {
            method: method.to_string(),
            url: url.to_string(),
            body,
        });
        self.queue
            .lock()
            .expect("lock")
            .pop_front()
            .unwrap_or_else(|| panic!("unexpected HTTP call: {method} {url}"))
    }
}

impl HttpTransport for MockHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        match self.next_reply(
            &request.method,
            &request.url,
            request.body.clone().unwrap_or_default(),
        ) {
            MockReply::Json { status, body, .. } => Ok(HttpResponse { status, body }),
            MockReply::Bytes { status, body, .. } => Ok(HttpResponse {
                status,
                body: String::from_utf8_lossy(&body).to_string(),
            }),
        }
    }

    fn send_bytes_with_headers(
        &self,
        request: &BinaryHttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        let (status, headers, bytes) = self.fetch_bytes(request)?;
        Ok((
            HttpResponse {
                status,
                body: String::from_utf8_lossy(&bytes).to_string(),
            },
            headers,
        ))
    }

    fn fetch_bytes(
        &self,
        request: &BinaryHttpRequest,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let body_text = String::from_utf8_lossy(&request.body).to_string();
        match self.next_reply(&request.method, &request.url, body_text) {
            MockReply::Json {
                status,
                headers,
                body,
            } => Ok((status, headers, body.into_bytes())),
            MockReply::Bytes {
                status,
                headers,
                body,
            } => Ok((status, headers, body)),
        }
    }
}

pub struct RecordingClock {
    now: Mutex<Instant>,
    sleeps: Mutex<Vec<Duration>>,
}

impl RecordingClock {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(Instant::now()),
            sleeps: Mutex::new(Vec::new()),
        })
    }

    pub fn sleeps(&self) -> Vec<Duration> {
        self.sleeps.lock().expect("lock").clone()
    }
}

impl PollClock for RecordingClock {
    fn now(&self) -> Instant {
        *self.now.lock().expect("lock")
    }

    fn sleep_interruptible(&self, dur: Duration, cancel: &AtomicBool) -> bool {
        if cancel.load(Ordering::SeqCst) {
            return true;
        }
        self.sleeps.lock().expect("lock").push(dur);
        let mut now = self.now.lock().expect("lock");
        *now += dur;
        cancel.load(Ordering::SeqCst)
    }
}

pub fn write_capped_policy(
    app_data: &Path,
    workspace: &Path,
    per_run_usd: Option<f64>,
    per_day_usd: Option<f64>,
    per_pay_usd: Option<f64>,
) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let mut caps = Vec::new();
    if let Some(v) = per_run_usd {
        caps.push(format!("\"per_run_usd\": {v}"));
    }
    if let Some(v) = per_day_usd {
        caps.push(format!("\"per_day_usd\": {v}"));
    }
    if let Some(v) = per_pay_usd {
        caps.push(format!("\"per_action_class_usd\": {{\"pay\": {v}}}"));
    }
    let policy = format!(
        r#"{{
          "policy_version": "1.1.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}],
            "commands": [],
            "domains": [{{"id": "loopback", "value": "127.0.0.1", "private": true, "auto_allow": false}}]
          }},
          "caps": {{{}}},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display(),
        caps.join(", ")
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy file");
}

pub fn sample_request(
    adapter: &str,
    model: &str,
    mode: VideoGenMode,
    resolution: VideoGenResolution,
    duration_s: u64,
    stage: VideoGenStage,
) -> VideoGenRequest {
    VideoGenRequest {
        adapter: adapter.to_string(),
        model: model.to_string(),
        mode,
        prompt: "Slow push-in over coffee desk".to_string(),
        resolution,
        duration_s,
        aspect_ratio: "16:9".to_string(),
        stage,
        contains_ai_face: false,
        continuity: Default::default(),
    }
}
