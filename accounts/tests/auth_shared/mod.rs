#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;

use crate::auth_support::{RawResponse, call_at, cookie_jar, json_headers, temp_dir};
use hutch_accounts::http::ServerHandle;
use hutch_accounts::server::Config;
use serde_json::{Value, json};

pub const PASSWORD: &str = "correct-horse-battery-42";
pub const START_CLOCK: u64 = 1_800_000_000;

pub struct Shared {
    pub _handles: (ServerHandle, ServerHandle),
    pub ports: (u16, u16),
    pub dir: PathBuf,
    pub data_file: PathBuf,
    pub mail_file: PathBuf,
    pub clock_file: PathBuf,
}

impl Shared {
    pub fn start(name: &str) -> Self {
        let dir = temp_dir(name);
        let data_file = dir.join("accounts.json");
        let mail_file = dir.join("mail.txt");
        let clock_file = dir.join("clock");
        std::fs::write(&clock_file, START_CLOCK.to_string()).expect("clock");
        let config = Config {
            listen: "127.0.0.1:0".to_string(),
            data_file: data_file.clone(),
            clock_file: Some(clock_file.clone()),
            mail_command: Some(vec![
                "tee".to_string(),
                "-a".to_string(),
                mail_file.display().to_string(),
            ]),
            ..Config::default()
        };
        let (a, _) = hutch_accounts::serve(config.clone()).expect("serve a");
        let (b, _) = hutch_accounts::serve(config).expect("serve b");
        let ports = (a.addr().port(), b.addr().port());
        Self {
            _handles: (a, b),
            ports,
            dir,
            data_file,
            mail_file,
            clock_file,
        }
    }

    pub fn call(
        &self,
        which: usize,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> RawResponse {
        let port = if which == 0 {
            self.ports.0
        } else {
            self.ports.1
        };
        let host = format!("127.0.0.1:{port}");
        call_at(port, &host, method, path, headers, body)
    }

    pub fn json(
        &self,
        which: usize,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<&Value>,
    ) -> (RawResponse, Value) {
        let text = body.map(|value| value.to_string()).unwrap_or_default();
        let response = self.call(which, method, path, headers, &text);
        let value =
            serde_json::from_str(&response.body).unwrap_or_else(|_| json!({"raw": response.body}));
        (response, value)
    }

    pub fn advance(&self, seconds: u64) {
        let now = std::fs::read_to_string(&self.clock_file)
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(START_CLOCK);
        std::fs::write(&self.clock_file, (now + seconds).to_string()).expect("clock");
    }

    pub fn mail_tokens(&self, prefix: &str) -> Vec<String> {
        let text = std::fs::read_to_string(&self.mail_file).unwrap_or_default();
        let marker = format!("{prefix}token=");
        let mut tokens = Vec::new();
        let mut rest = text.as_str();
        while let Some(index) = rest.find(&marker) {
            let start = index + marker.len();
            tokens.push(
                rest[start..]
                    .chars()
                    .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                    .collect(),
            );
            rest = &rest[start..];
        }
        tokens
    }
}

pub fn signup_in(shared: &Shared, which: usize, email: &str) -> (Value, HashMap<String, String>) {
    let empty = json_headers(&HashMap::new(), &[]);
    let (response, _) = shared.json(
        which,
        "POST",
        "/v1/auth/signup",
        &empty,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(response.status, 202);
    let (response, value) = shared.json(
        which,
        "POST",
        "/v1/auth/signin",
        &empty,
        Some(&json!({"email": email, "password": PASSWORD})),
    );
    assert_eq!(response.status, 200, "{value}");
    let mut jar = HashMap::new();
    cookie_jar(&response, &mut jar);
    (value, jar)
}

pub fn csrf_of(value: &Value) -> String {
    value["csrf_token"].as_str().expect("csrf").to_string()
}
