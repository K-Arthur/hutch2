use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use hutch_daemon::json::{self, Json};

use crate::harness::TOKEN;

pub fn write_policy(app_data: &Path, workspace: &Path, ttl: u32) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let skills = app_data.join("skills");
    let policy = format!(
        r#"{{
          "policy_version": "1.1.0",
          "workspace": "{}",
          "park_ttl_seconds": {ttl},
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [
              {{"id": "ws", "value": "{}", "auto_allow": true}},
              {{"id": "skills", "value": "{}", "auto_allow": true}}
            ],
            "commands": [{{"id": "python3", "value": "python3", "auto_allow": true}}]
          }},
          "caps": {{}},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display(),
        skills.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

pub fn call(port: u16, method: &str, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let key = key
        .map(|key| format!("Idempotency-Key: {key}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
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
    let value = json::parse(&body).unwrap_or(Json::Null);
    (status, value)
}
