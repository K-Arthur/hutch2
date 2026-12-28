#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Supervisor, paths};
use hutch_daemon::time::{add_seconds, now_rfc3339};

use crate::base_support::{TestDir, config, pin_for, write_fake};
use crate::provider_support::{MemoryCredentials, MockRequest, MockServer};
use crate::setup::{
    ACTING_PROVIDER, CheckerScript, SCRIPT, TOKEN, call, prepare_app, start_checker,
    write_bot_config,
};

pub struct Harness {
    _dir: TestDir,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub port: u16,
    pub script: Arc<Mutex<CheckerScript>>,
    pub server: MockServer,
    pub credentials: Arc<MemoryCredentials>,
    channel: Option<Channel>,
}

impl Harness {
    pub fn new(
        name: &str,
        tool: &str,
        raw_input: &Json,
        summary: &str,
        vote: &str,
        reason: &str,
    ) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        let (server, script) = start_checker(vote, reason);
        let credentials = prepare_app(&app_data, &workspace, server.url());
        let template = SCRIPT
            .replace("__TOOL__", &Json::string(tool).to_string())
            .replace("__RAW__", &raw_input.to_string())
            .replace("__SUMMARY__", &Json::string(summary).to_string());
        let binary = write_fake(dir.path(), "acp", &template);
        let pin = pin_for(&binary, "0.9.1", name);
        let mut settings = config(app_data.clone(), Some(binary), pin, Duration::from_secs(2));
        settings.credential_store = Some(credentials.clone());
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: ACTING_PROVIDER.to_string(),
                model: "vendor/executor".to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            _dir: dir,
            app_data,
            workspace,
            port,
            script,
            server,
            credentials,
            channel: Some(channel),
        }
    }

    pub fn set_vote(&self, vote: &str, reason: &str) {
        let mut script = self.script.lock().expect("script");
        script.vote = vote.to_string();
        script.reason = reason.to_string();
        script.fail_status = None;
    }

    pub fn set_fail(&self, status: u16) {
        self.script.lock().expect("script").fail_status = Some(status);
    }

    pub fn set_same_provider_checker(&self) {
        let router_path = hutch_daemon::provider::router_path(&self.app_data);
        let value =
            hutch_daemon::json::parse(&std::fs::read_to_string(&router_path).expect("router.json"))
                .expect("router json");
        let mut entries = value.as_object().expect("object").to_vec();
        entries.retain(|(key, _)| key != "intent_checker");
        entries.push((
            "intent_checker".to_string(),
            Json::object(vec![
                ("provider", Json::string(ACTING_PROVIDER)),
                ("model", Json::string("vendor/cheap")),
            ]),
        ));
        std::fs::write(router_path, Json::Object(entries).to_string()).expect("rewrite router");
    }

    pub fn remove_checker_config(&self) {
        let router_path = hutch_daemon::provider::router_path(&self.app_data);
        let value =
            hutch_daemon::json::parse(&std::fs::read_to_string(&router_path).expect("router.json"))
                .expect("router json");
        let mut entries = value.as_object().expect("object").to_vec();
        entries.retain(|(key, _)| key != "intent_checker");
        std::fs::write(router_path, Json::Object(entries).to_string()).expect("rewrite router");
    }

    pub fn store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("store")
    }

    pub fn checker_requests(&self) -> Vec<MockRequest> {
        self.server.requests()
    }

    pub fn create_run(&self, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
        ]);
        let (status, value) = self.post("/v1/runs", Some(key), &body.to_string());
        assert_eq!(status, 201, "{value}");
        value
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    pub fn create_private(&self, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
            ("private", Json::from(true)),
            ("model_override", Json::string("cloud-model")),
            ("provider", Json::string(ACTING_PROVIDER)),
        ]);
        let (status, value) = self.post("/v1/runs", Some(key), &body.to_string());
        assert_eq!(status, 201, "{value}");
        value
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    pub fn post(&self, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        call(self.port, "POST", path, key, body)
    }

    pub fn get(&self, path: &str) -> (u16, Json) {
        call(self.port, "GET", path, None, "")
    }

    pub fn get_ok(&self, path: &str) -> Json {
        let (status, value) = self.get(path);
        assert_eq!(status, 200, "{path}: {value}");
        value
    }

    pub fn detail(&self, run_id: &str) -> Json {
        self.get_ok(&format!("/v1/runs/{run_id}/detail"))
    }

    pub fn wait_state(&self, run_id: &str, wanted: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let detail = self.detail(run_id);
            let state = detail
                .get("run")
                .and_then(|run| run.get("state"))
                .and_then(Json::as_str)
                .unwrap_or("");
            if state == wanted {
                return detail;
            }
            if Instant::now() >= deadline {
                panic!("run {run_id} never reached {wanted}: {detail}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait_approval(&self, run_id: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let approvals = self.get_ok("/v1/approvals?state=pending");
            if let Some(approval) = approvals.as_array().and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("run_id").and_then(Json::as_str) == Some(run_id))
            }) {
                return approval.clone();
            }
            if Instant::now() >= deadline {
                panic!("no pending approval for run {run_id}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn decide(&self, approval_id: &str, decision: &str, key: &str) -> (u16, Json) {
        let body = Json::object(vec![("decision", Json::string(decision))]);
        self.post(
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(key),
            &body.to_string(),
        )
    }

    pub fn future(&self, seconds: u64) -> String {
        add_seconds(&now_rfc3339(), seconds).expect("future timestamp")
    }

    pub fn write_bot(&self, id: &str, job_description: &str) {
        write_bot_config(&self.app_data, id, job_description);
    }

    pub fn tick(&self, now: &str) -> Json {
        self.channel
            .as_ref()
            .expect("channel open")
            .scheduler_tick(now)
            .expect("scheduler tick")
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
