use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Pin, Supervisor, SupervisorConfig};

use crate::harness_support;
use crate::support::{self, STREAM_ACP, TestDir};

pub const TOKEN: &str = "proposal-test-token-0123456789";

pub struct Harness {
    _dir: TestDir,
    app_data: PathBuf,
    channel: Option<Channel>,
    pub port: u16,
}

impl Harness {
    pub fn new(name: &str, ttl: u32) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = app_data.join("workspace");
        harness_support::write_policy(&app_data, &workspace, ttl);
        let binary = support::write_fake(dir.path(), "acp", STREAM_ACP);
        let pin = support::pin_for(&binary, "0.9.1", name);
        let mut supervisor =
            Supervisor::new(settings(&app_data, &binary, &pin)).expect("supervisor");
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
            app_data,
            _dir: dir,
            channel: Some(channel),
            port,
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn store(&self) -> Arc<Store> {
        self.channel
            .as_ref()
            .expect("channel open")
            .store()
            .expect("store")
    }

    pub fn create_run(&self, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string("default")),
        ]);
        let (status, value) = self.post("/v1/runs", Some(key), &body.to_string());
        assert_eq!(status, 201, "{value}");
        let run_id = value
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string();
        self.wait_completed(&run_id);
        run_id
    }

    pub fn wait_completed(&self, run_id: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let detail = self.store().run(run_id).expect("run").expect("detail");
            if detail.run.state == "completed" {
                return;
            }
            if Instant::now() >= deadline {
                panic!("run {run_id} never completed: {}", detail.run.state);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn write_bot(&self, id: &str, tools: &[&str]) {
        let directory = self.app_data.join("bots");
        std::fs::create_dir_all(&directory).expect("bots dir");
        let config = Json::object(vec![
            ("schema_version", Json::string("1.0.0")),
            ("id", Json::string(id)),
            ("name", Json::string(format!("Bot {id}"))),
            ("face", Json::string("resident-test")),
            ("job_description", Json::string(format!("{id} jobs"))),
            ("persona", Json::string("TEST-PERSONA")),
            (
                "tools",
                Json::Array(tools.iter().map(|tool| Json::string(*tool)).collect()),
            ),
            ("workspace", Json::string("workspace")),
            (
                "schedule",
                Json::object(vec![("kind", Json::string("manual"))]),
            ),
            ("triggers", Json::Array(Vec::new())),
            (
                "memory",
                Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
            ),
        ]);
        std::fs::write(directory.join(format!("{id}.json")), config.to_string())
            .expect("bot config");
    }

    pub fn write_scheduled_bot(&self, id: &str, job: &str) {
        let directory = self.app_data.join("bots");
        std::fs::create_dir_all(&directory).expect("bots dir");
        let config = Json::object(vec![
            ("schema_version", Json::string("1.0.0")),
            ("id", Json::string(id)),
            ("name", Json::string(format!("Bot {id}"))),
            ("face", Json::string("resident-test")),
            ("job_description", Json::string(job)),
            ("persona", Json::string("TEST-PERSONA")),
            ("tools", Json::Array(vec![Json::string("shell")])),
            ("workspace", Json::string("workspace")),
            (
                "schedule",
                Json::object(vec![
                    ("kind", Json::string("cron")),
                    ("expression", Json::string("15 10 15 12 *")),
                    ("timezone", Json::string("America/Vancouver")),
                ]),
            ),
            ("triggers", Json::Array(Vec::new())),
            (
                "memory",
                Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
            ),
        ]);
        std::fs::write(directory.join(format!("{id}.json")), config.to_string())
            .expect("bot config");
    }

    pub fn tick(&self, now: &str) -> Json {
        self.channel
            .as_ref()
            .expect("channel open")
            .scheduler_tick(now)
            .expect("scheduler tick")
    }

    pub fn post(&self, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        harness_support::call(self.port, "POST", path, key, body)
    }

    pub fn get(&self, path: &str) -> (u16, Json) {
        harness_support::call(self.port, "GET", path, None, "")
    }

    pub fn submit(&self, body: &Json) -> (u16, Json) {
        self.post(
            "/v1/proposals",
            Some("proposal-idem-key-0001"),
            &body.to_string(),
        )
    }

    pub fn decide(&self, approval_id: &str, decision: &str) -> (u16, Json) {
        let body = Json::object(vec![("decision", Json::string(decision))]).to_string();
        let key = format!("proposal-decision-{approval_id}");
        self.post(
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(&key),
            &body,
        )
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

fn settings(app_data: &Path, binary: &Path, pin: &Pin) -> SupervisorConfig {
    support::config(
        app_data.to_path_buf(),
        Some(binary.to_path_buf()),
        pin.clone(),
        Duration::from_secs(2),
    )
}
