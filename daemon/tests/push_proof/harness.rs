use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::harness_support::{self, TOKEN};
use crate::support::{TestDir, pin_for, write_fake, write_policy};
use crate::transport::FakeTransport;
use hutch_accounts::http::ServerHandle;
use hutch_accounts::server::AccountService;

pub use crate::harness_support::APPROVAL_SCRIPT;

pub struct Harness {
    _dir: TestDir,
    app_data: std::path::PathBuf,
    channel: Option<Channel>,
    pub port: u16,
    pub transport: Arc<FakeTransport>,
    phone: Mutex<Option<PairedPhone>>,
    _accounts: Option<(ServerHandle, Arc<AccountService>)>,
}

#[derive(Clone)]
pub struct PairedPhone {
    pub device_id: String,
    pub signing: SigningKey,
}

impl Harness {
    pub fn new(name: &str, script: &str) -> Self {
        Self::build(name, script, false, 60, false)
    }

    pub fn new_with_providers(name: &str, script: &str) -> Self {
        Self::build(name, script, true, 60, false)
    }

    pub fn new_with_ttl(name: &str, script: &str, ttl: u32) -> Self {
        Self::build(name, script, false, ttl, false)
    }

    pub fn new_with_relay(name: &str, script: &str) -> Self {
        Self::build(name, script, false, 60, true)
    }

    fn build(name: &str, script: &str, providers: bool, ttl: u32, relay: bool) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        write_policy(&app_data, &dir.path().join("workspace"), ttl);
        if providers {
            harness_support::write_providers(&app_data);
        }
        let binary = write_fake(dir.path(), "acp", script);
        let pin = pin_for(&binary, "0.9.1", name);
        let transport = FakeTransport::new();
        let settings = harness_support::settings(&dir, &binary, &pin, Arc::clone(&transport));
        if relay {
            let config = r#"{"base_url":"http://relay.test","registration_token":"relay-register-token","app":"com.hutch.pushproof","environment":"prod"}"#;
            std::fs::write(app_data.join("relay.json"), config).expect("relay config");
        }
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
        let accounts = if relay {
            Some(link_active_trial(
                &app_data,
                &dir.path().join("accounts.json"),
                port,
            ))
        } else {
            None
        };
        Self {
            app_data,
            _dir: dir,
            channel: Some(channel),
            port,
            transport,
            phone: Mutex::new(None),
            _accounts: accounts,
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("store")
    }

    pub fn get(&self, path: &str) -> (u16, Json) {
        harness_support::call(self.port, "GET", path, None, &[], "")
    }

    pub fn get_ok(&self, path: &str) -> Json {
        let (status, value) = self.get(path);
        assert_eq!(status, 200, "{path}: {value}");
        value
    }

    pub fn post(&self, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        harness_support::call(self.port, "POST", path, key, &[], body)
    }

    pub fn delete_ok(&self, path: &str) -> (u16, Json) {
        harness_support::call(self.port, "DELETE", path, None, &[], "")
    }

    pub fn post_with_headers(
        &self,
        path: &str,
        key: Option<&str>,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, Json) {
        harness_support::call(self.port, "POST", path, key, headers, body)
    }

    pub fn register(&self, token: &str) -> Json {
        let body = Json::object(vec![
            ("platform", Json::string("android")),
            ("token", Json::string(token)),
        ])
        .to_string();
        let (status, value) = self.post("/v1/push/devices", None, &body);
        assert_eq!(status, 200, "{value}");
        value
    }

    pub fn create_run(&self, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
        ])
        .to_string();
        let (status, value) = self.post("/v1/runs", Some(key), &body);
        assert_eq!(status, 201, "{value}");
        value
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    pub fn create_private(&self, prompt: &str, key: &str) -> (u16, Json) {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
            ("private", Json::from(true)),
            ("model_override", Json::string("cloud-model")),
            ("provider", Json::string("openrouter")),
        ]);
        self.post("/v1/runs", Some(key), &body.to_string())
    }

    pub fn pair_phone(&self, token: &str) -> PairedPhone {
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let public_key = harness_support::hex(signing.verifying_key().as_bytes());
        let (status, session) = self.post("/v1/pairing/sessions", None, "");
        assert_eq!(status, 201, "{session}");
        let session_id = session
            .get("session_id")
            .and_then(Json::as_str)
            .expect("session id");
        let code = session.get("code").and_then(Json::as_str).expect("code");
        let body = Json::object(vec![
            ("session_id", Json::string(session_id)),
            ("code", Json::string(code)),
            ("platform", Json::string("android")),
            ("token", Json::string(token)),
            ("public_key", Json::string(&public_key)),
            ("device_name", Json::string("Test Phone")),
        ])
        .to_string();
        let (status, paired) = self.post("/v1/pairing/complete", None, &body);
        assert_eq!(status, 200, "{paired}");
        let device_id = paired
            .get("id")
            .and_then(Json::as_str)
            .expect("device id")
            .to_string();
        let phone = PairedPhone { device_id, signing };
        *self.phone.lock().expect("phone lock") = Some(phone.clone());
        phone
    }

    pub fn decide(&self, approval_id: &str, key: &str, decision: &str, phone: bool) -> (u16, Json) {
        let body = Json::object(vec![("decision", Json::string(decision))]).to_string();
        let owned: Vec<(String, String)> = if phone {
            let paired = self
                .phone
                .lock()
                .expect("phone lock")
                .clone()
                .expect("pair a phone before signing a decision");
            let timestamp = harness_support::now_millis();
            let nonce = format!("{:032x}", crate::harness_support::nonce_counter());
            harness_support::signed_headers(
                &paired.device_id,
                &paired.signing,
                approval_id,
                decision,
                &timestamp,
                &nonce,
            )
        } else {
            Vec::new()
        };
        let headers: Vec<(&str, &str)> = owned
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        self.post_with_headers(
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(key),
            &headers,
            &body,
        )
    }

    pub fn wait_for_run_state(&self, run_id: &str, wanted: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let (status, value) = self.get(&format!("/v1/runs/{run_id}"));
            if status == 200 && value.get("state").and_then(Json::as_str) == Some(wanted) {
                return value;
            }
            if Instant::now() >= deadline {
                panic!("run {run_id} never reached {wanted}: status {status} {value}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}

fn link_active_trial(
    app_data: &Path,
    data_file: &Path,
    daemon_port: u16,
) -> (ServerHandle, Arc<AccountService>) {
    let config = hutch_accounts::server::Config {
        listen: "127.0.0.1:0".to_string(),
        data_file: data_file.to_path_buf(),
        stripe_api_base: None,
        stripe_secret: None,
        stripe_webhook_secret: None,
        clock_file: None,
        ..Default::default()
    };
    let (server, service) = hutch_accounts::serve(config).expect("accounts service");
    let (account_id, token, _) =
        hutch_accounts::handlers::create_account_record(&service, "relay-test@example.com")
            .expect("create account");
    hutch_accounts::handlers::start_trial(&service, &account_id, &token).expect("start trial");
    let base_url = format!("http://127.0.0.1:{}", server.addr().port());
    let body = Json::object(vec![
        ("base_url", Json::string(base_url)),
        ("account_id", Json::string(account_id)),
        ("account_token", Json::string(token)),
    ])
    .to_string();
    let (status, value) =
        harness_support::call(daemon_port, "POST", "/v1/account", None, &[], &body);
    assert_eq!(status, 200, "link account: {value}");
    let _ = app_data;
    (server, service)
}
