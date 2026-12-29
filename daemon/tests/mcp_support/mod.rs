use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_daemon::bots::config as bot_config;
use hutch_daemon::bots::config::{BotConfig, MemoryConfig, Schedule};
use hutch_daemon::json::Json;
use hutch_daemon::mcp;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::time::now_rfc3339;

use crate::support::TestDir;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_server.py")
}

fn bot(id: &str, tools: &[&str]) -> BotConfig {
    BotConfig {
        id: id.to_string(),
        name: format!("Bot {id}"),
        face: format!("resident-{id}"),
        job_description: format!("{id} jobs"),
        persona: format!("{id}-PERSONA"),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: format!("work/{id}"),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    }
}

fn write_server(app_data: &Path, log: &Path, with_price: bool) {
    let path = mcp::server_path(app_data, "fixture");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("mcp dir");
    }
    let prices = if with_price {
        r#","prices":{"lookup":0.002}"#
    } else {
        ""
    };
    let config = format!(
        r#"{{
          "schema_version":"1.0.0",
          "name":"fixture",
          "transport":"stdio",
          "command":"python3",
          "args":["{}"],
          "env":{{"FIXTURE_LOG":"{}"}},
          "allowlist":["lookup","update"],
          "tool_classes":{{"lookup":"read","update":"write"}}{prices}
        }}"#,
        fixture().display(),
        log.display()
    );
    std::fs::write(path, config).expect("write server config");
}

fn write_policy(app_data: &Path, caps: &str, auto_allow_paths: bool) {
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let workspace = app_data.join("work/alpha");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("work/beta")).expect("beta dir");
    let policy = format!(
        r#"{{
          "policy_version":"1.0.0",
          "workspace":"{}",
          "park_ttl_seconds":60,
          "barred_classes":["sign"],
          "allowlists":{{
            "apps":[{{"id":"mcp-fixture","value":"fixture","classes":["read"],"auto_allow":false}}],
            "paths":[{{"id":"ws","value":"{}","auto_allow":{}}}]
          }},
          "caps":{caps},
          "profile_by_bot":{{}}
        }}"#,
        workspace.display(),
        workspace.display(),
        auto_allow_paths
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

pub struct Env {
    _dir: TestDir,
    pub app_data: PathBuf,
    pub log: PathBuf,
    pub store: Arc<Store>,
    pub gate: Arc<PolicyGate>,
}

impl Env {
    pub fn new(name: &str, caps: &str, auto_allow_paths: bool, with_price: bool) -> Self {
        let dir = TestDir::new(name);
        let app_data = dir.app_data();
        let log = dir.path().join("fixture-mcp.log");
        write_server(&app_data, &log, with_price);
        write_policy(&app_data, caps, auto_allow_paths);
        bot_config::save(
            &app_data,
            &bot("alpha", &["mcp.fixture.lookup", "mcp.fixture.update"]),
        )
        .expect("alpha");
        bot_config::save(&app_data, &bot("beta", &["shell"])).expect("beta");
        let store = Arc::new(
            Store::open(hutch_daemon::supervisor::paths::transcript_path(&app_data))
                .expect("store"),
        );
        let gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store)).expect("gate"));
        Self {
            _dir: dir,
            app_data,
            log,
            store,
            gate,
        }
    }

    pub fn start_run(&self, run_id: &str, bot_id: &str, prompt: &str) {
        self.store
            .start_run(RunStart {
                run_id: run_id.to_string(),
                session_id: Some("sess-mcp".to_string()),
                prompt: prompt.to_string(),
                bot_id: bot_id.to_string(),
                backend: "zeroclaw".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
                routing_chain: Vec::new(),
                routing_index: 0,
                turn: 1,
                occurred_at: now_rfc3339(),
            })
            .expect("start run");
    }

    pub fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

pub fn event<'a>(detail: &'a hutch_daemon::store::RunDetail, kind: &str) -> &'a Json {
    detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
        .unwrap_or_else(|| panic!("missing event {kind}"))
}
