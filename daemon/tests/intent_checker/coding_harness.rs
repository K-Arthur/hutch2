use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::types::{ProviderKind, Tier};
use hutch_daemon::provider::{IntentCheckerChoice, write_provider_record, write_router_config};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Supervisor, paths};

use crate::base_support::{TestDir, config, pin_for, write_fake};
use crate::coding_support::{
    BOT, CALCULATOR_BUGGY, CALCULATOR_TEST, MODEL, TOKEN, setup_app_files,
};
use crate::provider_support::{
    MemoryCredentials, MockServer, default_rules, model, provider_record, router_config,
};
use crate::setup::{ACTING_PROVIDER, CHECKER_MODEL, CHECKER_PROVIDER, start_checker};

pub struct CodingHarness {
    dir: TestDir,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub port: u16,
    pub server: MockServer,
    channel: Option<Channel>,
}

impl CodingHarness {
    pub fn new(name: &str, script_template: &str, vote: &str, reason: &str) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        std::fs::write(workspace.join("calculator.py"), CALCULATOR_BUGGY).expect("calculator");
        std::fs::write(workspace.join("test_calculator.py"), CALCULATOR_TEST).expect("test");
        setup_app_files(&app_data, &workspace, "env:UNUSED_CODING_TEST");
        let (server, _script) = start_checker(vote, reason);
        write_checker_config(&app_data, server.url());
        let credentials = Arc::new(
            MemoryCredentials::new()
                .with("env:HUTCH_CODING_CHECKER", "coding-checker-secret")
                .with("env:UNUSED_CODING_TEST", "unused-secret"),
        );
        let store_credentials: Arc<dyn hutch_daemon::provider::CredentialStore> =
            credentials.clone();
        let channel = open_channel(&dir, &app_data, name, script_template, &store_credentials);
        let port = channel.port();
        Self {
            dir,
            app_data,
            workspace,
            port,
            server,
            channel: Some(channel),
        }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn store(&self) -> Store {
        Store::open(paths::transcript_path(&self.app_data)).expect("store")
    }

    pub fn start_coding(&self, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string(BOT)),
            ("chat_id", Json::string("chat-1")),
        ]);
        let (status, value) = self.post_json("/v1/coding/runs", Some(key), &body.to_string());
        assert_eq!(status, 201, "{value}");
        value
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    pub fn post_json(&self, path: &str, key: Option<&str>, body: &str) -> (u16, Json) {
        let auth = format!("Bearer {TOKEN}");
        let key = key.unwrap_or("");
        let extra = [("Idempotency-Key", key), ("Authorization", auth.as_str())];
        let (status, text) =
            crate::coding_support::call(self.port, "POST", path, Some(&extra), body);
        (status, json::parse(&text).unwrap_or(Json::Null))
    }

    pub fn detail(&self, run_id: &str) -> Json {
        crate::coding_support::get(self.port, &format!("/v1/runs/{run_id}/detail"))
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
                panic!("coding run {run_id} never reached {wanted}: {detail}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait_terminal(&self, run_id: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let detail = self.detail(run_id);
            if detail
                .get("run")
                .and_then(|run| run.get("terminal"))
                .and_then(Json::as_bool)
                == Some(true)
            {
                return detail;
            }
            if Instant::now() >= deadline {
                panic!("coding run {run_id} never terminated: {detail}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn pending_approval(&self, run_id: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let approvals = crate::coding_support::get(
                self.port,
                &format!("/v1/approvals?state=pending&run_id={run_id}"),
            );
            if let Some(approval) = approvals
                .as_array()
                .and_then(|items| items.first())
                .cloned()
            {
                return approval;
            }
            if Instant::now() >= deadline {
                panic!("no pending coding approval for {run_id}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn decide(&self, approval_id: &str, decision: &str, key: &str) -> (u16, Json) {
        let body = Json::object(vec![("decision", Json::string(decision))]);
        self.post_json(
            &format!("/v1/approvals/{approval_id}/decision"),
            Some(key),
            &body.to_string(),
        )
    }

    pub fn artifact(&self, run_id: &str) -> Json {
        crate::coding_support::get(self.port, &format!("/v1/coding/runs/{run_id}/diff"))
    }
}

impl Drop for CodingHarness {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}

fn open_channel(
    dir: &TestDir,
    app_data: &Path,
    name: &str,
    script_template: &str,
    credentials: &Arc<dyn hutch_daemon::provider::CredentialStore>,
) -> Channel {
    let template = script_template
        .replace(
            "__LOG_PATH__",
            &dir.path().join("fake.log").to_string_lossy(),
        )
        .replace(
            "__TRIGGER_PATH__",
            &dir.path().join("trigger.txt").to_string_lossy(),
        )
        .replace(
            "__OUTSIDE_PATH__",
            &dir.path().join("outside.txt").to_string_lossy(),
        );
    let binary = write_fake(dir.path(), "fake-opencode", &template);
    let pin = pin_for(&binary, "0.9.0", name);
    let mut settings = config(
        app_data.to_path_buf(),
        Some(binary.clone()),
        pin,
        Duration::from_secs(2),
    );
    settings.coding_binary = Some(binary);
    settings.coding_start_timeout = Duration::from_secs(5);
    settings.coding_turn_timeout = Duration::from_secs(10);
    settings.coding_teardown_timeout = Duration::from_millis(800);
    settings.credential_store = Some(Arc::clone(credentials));
    let supervisor = Supervisor::new(settings).expect("supervisor");
    Channel::start(
        supervisor,
        ChannelConfig {
            port: 0,
            token: TOKEN.to_string(),
            provider: ACTING_PROVIDER.to_string(),
            model: MODEL.to_string(),
        },
    )
    .expect("channel")
}

pub fn write_checker_config(app_data: &Path, server_url: &str) {
    let checker = provider_record(
        CHECKER_PROVIDER,
        ProviderKind::OpenAi,
        &format!("{}/v1", server_url),
        "env:HUTCH_CODING_CHECKER",
        vec![model(
            CHECKER_MODEL,
            Tier::Cheap,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    write_provider_record(app_data, &checker).expect("checker provider");
    let mut bots = std::collections::BTreeMap::new();
    bots.insert(
        BOT.to_string(),
        hutch_daemon::provider::BotChoice {
            sticky: true,
            provider: Some(ACTING_PROVIDER.to_string()),
            model: Some(MODEL.to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    let mut router = router_config(&[ACTING_PROVIDER, CHECKER_PROVIDER], default_rules(), bots);
    router.intent_checker = Some(IntentCheckerChoice {
        provider: CHECKER_PROVIDER.to_string(),
        model: CHECKER_MODEL.to_string(),
    });
    write_router_config(app_data, &router).expect("router");
}
