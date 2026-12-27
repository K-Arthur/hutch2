//! The agent tool bridge: an assistant's run can use the Hutch media and Studio
//! tools its skills name, behind the policy gate, without ever holding the
//! daemon token. The fake agent in `agent_bridge/script.py` starts the bridge the
//! way ZeroClaw does: from config.toml, over stdio, with its own environment.

#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::{Supervisor, paths};

use harness::{TOKEN, call, decide, get, wait_for_approval, wait_for_state};
use support::{TestDir, config, pin_for, write_fake, write_policy};

const SCRIPT: &str = include_str!("agent_bridge/script.py");
const STUDIO_TOOLS: [&str; 12] = [
    "cut_and_render",
    "delivery_check",
    "delivery_check_resolve",
    "edit_plan_create",
    "edit_plan_get",
    "edit_plan_revise",
    "media_probe",
    "skill_catalog",
    "skill_read",
    "skill_use",
    "studio_platforms",
    "video_tool_preflight",
];

struct Bridge {
    dir: TestDir,
    channel: Option<Channel>,
    port: u16,
    app_data: PathBuf,
}

impl Bridge {
    fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        write_policy(&dir.app_data(), &dir.path().join("workspace"), 30);
        support::write_agent(&dir.app_data(), "test", &dir.path().join("workspace"));
        let binary = write_fake(dir.path(), "acp", SCRIPT);
        let pin = pin_for(&binary, "0.9.1", name);
        let mut settings = config(dir.app_data(), Some(binary), pin, Duration::from_secs(2));
        settings.config_dir = Some(dir.path().join("zeroclaw"));
        settings.bridge_command = Some(PathBuf::from(env!("CARGO_BIN_EXE_hutch-daemon")));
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
            app_data: dir.app_data(),
            dir,
            channel: Some(channel),
            port,
        }
    }

    fn add_studio_and_allow_its_skills(&self) {
        let (status, body) = call(self.port, "POST", "/v1/ready-made/studio/add", None, "{}");
        assert_eq!(status, 201, "{body}");
        for id in [
            "creator-edit-video",
            "creator-qc-and-fix",
            "creator-platform-specs",
        ] {
            let stored = get(self.port, &format!("/v1/skills/{id}"));
            let digest = stored.get("digest").and_then(Json::as_str).expect("digest");
            let body = Json::object(vec![("digest", Json::string(digest))]).to_string();
            let (status, reply) = call(
                self.port,
                "POST",
                &format!("/v1/skills/{id}/gate"),
                None,
                &body,
            );
            assert_eq!(status, 200, "{reply}");
        }
    }

    fn run(&self, bot: &str, prompt: &str, key: &str) -> String {
        let body = Json::object(vec![
            ("prompt", Json::string(prompt)),
            ("bot_id", Json::string(bot)),
        ])
        .to_string();
        let (status, body) = call(self.port, "POST", "/v1/runs", Some(key), &body);
        assert_eq!(status, 201, "{body}");
        json::parse(&body)
            .expect("json")
            .get("id")
            .and_then(Json::as_str)
            .expect("run id")
            .to_string()
    }

    fn log(&self) -> Vec<Json> {
        let path = self.dir.path().join("zeroclaw/bridge-log.jsonl");
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .collect()
    }

    fn logged(&self, event: &str) -> Vec<Json> {
        self.log()
            .into_iter()
            .filter(|entry| entry.get("event").and_then(Json::as_str) == Some(event))
            .collect()
    }

    fn wait_for_log(&self, event: &str) -> Json {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(found) = self.logged(event).into_iter().last() {
                return found;
            }
            assert!(Instant::now() < deadline, "no {event} in {:?}", self.log());
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn records(&self) -> Vec<Json> {
        Store::open(paths::transcript_path(&self.app_data))
            .expect("store")
            .records()
            .expect("records")
    }

    fn app_data(&self) -> &Path {
        &self.app_data
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            channel.shutdown();
            channel.wait();
        }
    }
}

fn names(entry: &Json) -> Vec<String> {
    entry
        .get("tools")
        .and_then(Json::as_array)
        .expect("tools")
        .iter()
        .filter_map(Json::as_str)
        .map(str::to_string)
        .collect()
}

fn of_type<'a>(records: &'a [Json], kind: &str) -> Vec<&'a Json> {
    records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some(kind))
        .collect()
}

fn tool_name(record: &Json) -> String {
    record
        .get("payload")
        .and_then(|payload| payload.get("tool_name"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

#[test]
fn a_studio_run_is_offered_the_tools_its_allowed_skills_name_and_nothing_else() {
    let b = Bridge::new("bridge-offered");
    b.add_studio_and_allow_its_skills();
    let run = b.run("studio", "CALL video_tool_preflight {}", "key-offered-1");
    wait_for_state(b.port, &run, "completed");
    let offered = b.wait_for_log("offered");
    assert_eq!(names(&offered), STUDIO_TOOLS, "{offered}");
    let config = b.logged("config");
    assert_eq!(config.len(), 1, "the agent config must name the bridge");
    assert_eq!(
        config[0].get("has_token_in_file").and_then(Json::as_bool),
        Some(false),
        "the bootstrap token must live in the environment, never in the config file"
    );
}

#[test]
fn the_person_only_tools_are_never_offered_to_any_assistant() {
    let b = Bridge::new("bridge-person-only");
    b.add_studio_and_allow_its_skills();
    let run = b.run("studio", "CALL video_tool_preflight {}", "key-person-1");
    wait_for_state(b.port, &run, "completed");
    let offered = names(&b.wait_for_log("offered"));
    for forbidden in [
        "edit_plan_approve",
        "studio_item_publish",
        "studio_item_submit",
        "studio_item_schedule",
        "studio_item_approve",
        "studio_account_connect",
        "studio_videogen_draft",
    ] {
        assert!(!offered.iter().any(|name| name == forbidden), "{forbidden}");
    }
}

#[test]
fn an_offered_read_runs_behind_the_gate_and_is_recorded_once() {
    let b = Bridge::new("bridge-read");
    b.add_studio_and_allow_its_skills();
    let run = b.run("studio", "CALL video_tool_preflight {}", "key-read-1");
    wait_for_state(b.port, &run, "completed");
    let result = b.wait_for_log("call_result");
    assert_eq!(
        result.get("is_error").and_then(Json::as_bool),
        Some(false),
        "{result}"
    );
    let records = b.records();
    let proposed: Vec<String> = of_type(&records, "tool.proposed")
        .into_iter()
        .map(tool_name)
        .collect();
    assert_eq!(proposed, vec!["hutch.video_tool_preflight"], "{proposed:?}");
    let executed: Vec<String> = of_type(&records, "tool.executed")
        .into_iter()
        .map(tool_name)
        .collect();
    assert_eq!(executed, vec!["hutch.video_tool_preflight"], "{executed:?}");
}

#[test]
fn an_offered_write_waits_for_the_person_and_runs_only_after_approval() {
    let b = Bridge::new("bridge-write");
    b.add_studio_and_allow_its_skills();
    let run = b.run(
        "studio",
        r#"CALL edit_plan_create {"project_id":"p1"}"#,
        "key-write-1",
    );
    let approval = wait_for_approval(b.port);
    let id = approval.get("id").and_then(Json::as_str).expect("id");
    assert!(
        of_type(&b.records(), "tool.executed").is_empty(),
        "nothing ran before the person decided"
    );
    let (status, reply) = decide(b.port, id, "key-write-decide-1", "approve_once", None);
    assert_eq!(status, 200, "{reply}");
    wait_for_state(b.port, &run, "completed");
    let result = b.wait_for_log("call_result");
    assert!(
        result.get("tool").and_then(Json::as_str) == Some("edit_plan_create"),
        "{result}"
    );
    assert_eq!(of_type(&b.records(), "tool.executed").len(), 1);
}

#[test]
fn a_tool_the_run_was_not_offered_is_refused_at_both_steps() {
    let b = Bridge::new("bridge-forced");
    b.add_studio_and_allow_its_skills();
    let run = b.run(
        "studio",
        r#"FORCE edit_plan_approve {"edit_plan_id":"x"}"#,
        "key-forced-1",
    );
    wait_for_state(b.port, &run, "completed");
    let permission = b.wait_for_log("permission");
    assert_eq!(
        permission.get("outcome").and_then(Json::as_str),
        Some("reject-once"),
        "the permission step must refuse a bridge tool that was not offered: {permission}"
    );
    let run = b.run(
        "studio",
        r#"RAW edit_plan_approve {"edit_plan_id":"x"}"#,
        "key-raw-1",
    );
    wait_for_state(b.port, &run, "completed");
    let result = b.wait_for_log("call_result");
    assert_eq!(
        result.get("is_error").and_then(Json::as_bool),
        Some(true),
        "{result}"
    );
    assert!(
        of_type(&b.records(), "tool.executed").is_empty(),
        "a refused tool must leave no execution"
    );
}

#[test]
fn a_bot_with_no_grants_is_offered_nothing() {
    let b = Bridge::new("bridge-none");
    let run = b.run("test", "CALL media_probe {}", "key-none-1");
    wait_for_state(b.port, &run, "completed");
    let offered = b.wait_for_log("offered");
    assert!(names(&offered).is_empty(), "{offered}");
    assert!(b.logged("not_offered").len() == 1);
}

#[test]
fn the_bridge_endpoint_rejects_the_daemon_token_and_unknown_credentials() {
    let b = Bridge::new("bridge-auth");
    let message = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let (status, _) = call(b.port, "POST", "/v1/agent-bridge/rpc", None, message);
    assert_eq!(status, 401, "the daemon token must not open the bridge");
    let (status, _) = bridge_call(b.port, "not-a-real-token", message);
    assert_eq!(status, 401);
    let (status, _) = bridge_call(b.port, "", message);
    assert_eq!(status, 401);
    assert!(b.app_data().exists());
}

fn bridge_call(port: u16, bearer: &str, body: &str) -> (u16, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = format!(
        "POST /v1/agent-bridge/rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    (status, body)
}
