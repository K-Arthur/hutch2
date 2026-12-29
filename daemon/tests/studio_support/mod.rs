#![allow(dead_code)]

const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::sha256;
use hutch_daemon::supervisor::Supervisor;

use crate::support::{TestDir, config, pin_for, write_fake};

pub const TOKEN: &str = "studio-test-token-0123456789";

pub struct Harness {
    pub dir: TestDir,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        crate::support::write_policy(&app_data, &workspace, 60);
        let acp = write_fake(dir.path(), "acp", crate::support::FAKE_ACP);
        let pin = pin_for(&acp, "0.9.0", name);
        let mut settings = config(app_data.clone(), Some(acp), pin, Duration::from_secs(2));
        settings.credential_store = Some(std::sync::Arc::new(
            hutch_daemon::provider::SystemCredentials::file_store_with_master(
                &app_data,
                TEST_VAULT_KEY,
            )
            .expect("vault"),
        ));
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: "test".to_string(),
                model: "fake".to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            dir,
            app_data,
            workspace,
            channel: Some(channel),
            port,
        }
    }

    pub fn write_file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.workspace.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("parent");
        }
        std::fs::write(&path, bytes).expect("write workspace file");
        path
    }

    pub fn media(
        &self,
        relative: &str,
        bytes: &[u8],
        width: u64,
        height: u64,
        duration_us: u64,
    ) -> Json {
        self.write_file(relative, bytes);
        let digest = sha256::sha256_hex(bytes);
        Json::object(vec![
            ("path", Json::string(relative)),
            ("sha256", Json::string(digest)),
            ("duration_us", Json::from(duration_us)),
            ("width", Json::from(width)),
            ("height", Json::from(height)),
            ("file_size_bytes", Json::from(bytes.len() as u64)),
            ("has_audio", Json::from(true)),
        ])
    }

    pub fn tick(&self, now: &str) -> Json {
        self.channel
            .as_ref()
            .expect("channel")
            .scheduler_tick(now)
            .expect("scheduler tick")
    }

    pub fn plan_file(&self, plan_id: &str) -> PathBuf {
        self.app_data
            .join("studio")
            .join("plans")
            .join(format!("{plan_id}.json"))
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
        let _ = &self.dir;
    }
}

pub fn call(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .expect("timeout");
    let payload = body.unwrap_or("");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
    }
    for (key, value) in headers {
        request.push_str(&format!("{key}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(payload);
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

pub fn request(port: u16, method: &str, path: &str, body: &Json) -> (u16, Json) {
    let payload = if matches!(body, Json::Null) {
        None
    } else {
        Some(body.to_string())
    };
    let (status, raw) = call(port, method, path, &[], payload.as_deref());
    (status, json::parse(&raw).unwrap_or(Json::Null))
}

pub fn get_json(port: u16, path: &str) -> (u16, Json) {
    request(port, "GET", path, &Json::Null)
}

pub fn post_json(port: u16, path: &str, body: &Json) -> (u16, Json) {
    request(port, "POST", path, body)
}

pub fn patch_json(port: u16, path: &str, body: &Json) -> (u16, Json) {
    request(port, "PATCH", path, body)
}

pub fn delete_json(port: u16, path: &str) -> (u16, Json) {
    request(port, "DELETE", path, &Json::Null)
}

pub fn field_str<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

pub fn create_plan(port: u16, name: &str, missed: &str, grace: u64) -> Json {
    let body = Json::object(vec![
        ("campaign", Json::object(vec![("name", Json::string(name))])),
        (
            "schedule_policy",
            Json::object(vec![
                ("missed", Json::string(missed)),
                ("grace_seconds", Json::from(grace)),
                ("normal_lateness_seconds", Json::from(5u64)),
            ]),
        ),
    ]);
    let (status, plan) = post_json(port, "/v1/studio/plans", &body);
    assert_eq!(status, 201, "create plan: {plan}");
    plan
}

pub fn add_vertical_short(
    harness: &Harness,
    plan_id: &str,
    title: &str,
    slot: Option<&str>,
) -> Json {
    let media = harness.media(
        "renders/short.mp4",
        b"fake-vertical-video",
        1080,
        1920,
        34_000_000,
    );
    let mut fields = vec![
        ("platform", Json::string("youtube_short")),
        ("publish_mode", Json::string("dry_run")),
        (
            "copy",
            Json::object(vec![
                ("title", Json::string(title)),
                (
                    "description",
                    Json::string(
                        "Behind the build. Three fixes that changed the cut. #buildinpublic",
                    ),
                ),
                (
                    "hashtags",
                    Json::Array(vec![
                        Json::string("#buildinpublic"),
                        Json::string("#studio"),
                    ]),
                ),
            ]),
        ),
        ("media", media),
    ];
    if let Some(slot) = slot {
        fields.push(("scheduled_for", Json::string(slot)));
    }
    let (status, item) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{plan_id}/items"),
        &Json::object(fields),
    );
    assert_eq!(status, 201, "add item: {item}");
    item
}

pub fn item_id(item: &Json) -> String {
    field_str(item, "item_id").to_string()
}

pub fn plan_id(plan: &Json) -> String {
    field_str(plan, "plan_id").to_string()
}

pub fn action(port: u16, plan: &str, item: &str, action: &str, body: &Json) -> (u16, Json) {
    let path = format!("/v1/studio/plans/{plan}/items/{item}/{action}");
    post_json(port, &path, body)
}

pub fn publish_ready(harness: &Harness, plan_id: &str, item_id: &str, slot: &str) {
    let (status, submitted) = action(
        harness.port,
        plan_id,
        item_id,
        "submit",
        &Json::object(vec![]),
    );
    assert_eq!(status, 200, "submit: {submitted}");
    let (status, scheduled) = action(
        harness.port,
        plan_id,
        item_id,
        "schedule",
        &Json::object(vec![
            ("scheduled_for", Json::string(slot)),
            ("timezone", Json::string("UTC")),
        ]),
    );
    assert_eq!(status, 200, "schedule: {scheduled}");
    let (status, approved) = action(
        harness.port,
        plan_id,
        item_id,
        "approve",
        &Json::object(vec![
            ("approved", Json::from(true)),
            ("decided_by", Json::string("tester")),
        ]),
    );
    assert_eq!(status, 200, "approve: {approved}");
}

pub fn read_plan(harness: &Harness, plan_id: &str) -> Json {
    let text = std::fs::read_to_string(harness.plan_file(plan_id)).expect("plan file");
    json::parse(&text).expect("plan json")
}

pub fn write_plan(harness: &Harness, plan: &Json) {
    let plan_id = field_str(plan, "plan_id");
    std::fs::write(harness.plan_file(plan_id), format!("{plan}\n")).expect("write plan");
}

pub fn find_item<'a>(plan: &'a Json, item_id: &str) -> &'a Json {
    plan.get("items")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
        })
        .expect("item in plan")
}

pub fn set_item_field(plan: &mut Json, item_id: &str, key: &str, value: Json) {
    let Some(Json::Array(items)) = plan.get_mut("items") else {
        return;
    };
    let Some(Json::Object(entries)) = items
        .iter_mut()
        .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
    else {
        return;
    };
    if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

pub fn set_provider_field(plan: &mut Json, item_id: &str, key: &str, value: Json) {
    let Some(Json::Array(items)) = plan.get_mut("items") else {
        return;
    };
    let Some(Json::Object(entries)) = items
        .iter_mut()
        .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
    else {
        return;
    };
    let Some((_, Json::Object(provider))) = entries.iter_mut().find(|(name, _)| name == "provider")
    else {
        return;
    };
    if let Some(entry) = provider.iter_mut().find(|(name, _)| name == key) {
        entry.1 = value;
    } else {
        provider.push((key.to_string(), value));
    }
}

pub fn write_json(path: &Path, value: &Json) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, format!("{value}\n")).expect("write json");
}
