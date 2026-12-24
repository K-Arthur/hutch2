use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::daemon_service::{DaemonService, LaunchOptions};
use crate::setup;

pub struct PracticeSession {
    service: DaemonService,
    client: DaemonClient,
    app_data: PathBuf,
    run_id: String,
    approval_id: String,
    workspace: PathBuf,
}

impl PracticeSession {
    pub fn client(&self) -> &DaemonClient {
        &self.client
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn approval_id(&self) -> &str {
        &self.approval_id
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn pid(&self) -> Option<u32> {
        self.service.pid()
    }

    pub fn shutdown(mut self) {
        self.service.shutdown();
    }
}

pub fn start(app_data: &Path) -> Result<PracticeSession, String> {
    let base = app_data.join("practice");
    let daemon_app = base.join("daemon");
    let workspace = base.join("workspace");
    std::fs::create_dir_all(&workspace)
        .map_err(|error| format!("cannot create {}: {error}", workspace.display()))?;
    setup::write_workspace_policy(&daemon_app, &workspace)?;
    setup::write_atomic(
        &daemon_app.join("desktop/approvals-settings.json"),
        "{\"batch_low_risk\":false}\n",
    )?;
    let source = practice_source()?;
    let size = std::fs::metadata(&source)
        .map_err(|error| format!("cannot read the practice binary: {error}"))?
        .len();
    let digest = sha256_file(&source)?;
    let options = LaunchOptions {
        source: Some(source),
        provider: Some("practice".to_string()),
        model: Some("practice".to_string()),
        pin_args: vec![
            "--version".to_string(),
            "hutch-practice".to_string(),
            "--commit".to_string(),
            "local".to_string(),
            "--size".to_string(),
            size.to_string(),
            "--sha256".to_string(),
            digest,
        ],
        env: vec![(
            "HUTCH_PRACTICE_WORKSPACE".to_string(),
            workspace.to_string_lossy().to_string(),
        )],
    };
    let service = DaemonService::start_with(&daemon_app, options)?;
    let client = service.client();
    match run_practice(&client) {
        Ok((run_id, approval_id)) => Ok(PracticeSession {
            service,
            client,
            app_data: daemon_app,
            run_id,
            approval_id,
            workspace,
        }),
        Err(error) => {
            let mut service = service;
            service.shutdown();
            Err(error)
        }
    }
}

fn run_practice(client: &DaemonClient) -> Result<(String, String), String> {
    start_engine(client)?;
    let run = client.request(
        "POST",
        "/v1/runs",
        Some(&json!({ "prompt": "PRACTICE_ONBOARDING", "bot_id": "default" })),
        Duration::from_secs(20),
    )?;
    let run_id = run
        .get("id")
        .and_then(Value::as_str)
        .ok_or("the practice run has no id")?
        .to_string();
    let approval_id = wait_approval(client, &run_id)?;
    Ok((run_id, approval_id))
}

fn start_engine(client: &DaemonClient) -> Result<(), String> {
    let _ = client.post(
        "/v1/daemon/start",
        Some(&json!({})),
        Duration::from_secs(30),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = client.get("/v1/daemon/status", Duration::from_secs(3))?;
        match status.get("state").and_then(Value::as_str) {
            Some("running") => return Ok(()),
            Some("failed" | "crashed" | "stopped") => {
                return Err(format!(
                    "the practice engine did not start: {}",
                    status
                        .get("detail")
                        .and_then(Value::as_str)
                        .unwrap_or("no detail")
                ));
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err("the practice engine did not become ready".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn wait_approval(client: &DaemonClient, run_id: &str) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let path = format!("/v1/approvals?state=pending&run_id={run_id}");
        let list = client.get(&path, Duration::from_secs(5))?;
        if let Some(id) = list
            .as_array()
            .and_then(|items| items.first())
            .and_then(|item| item.get("id"))
            .and_then(Value::as_str)
        {
            return Ok(id.to_string());
        }
        let detail = client
            .get(&format!("/v1/runs/{run_id}/detail"), Duration::from_secs(5))
            .ok();
        if let Some(state) = detail
            .as_ref()
            .and_then(|detail| detail.get("run"))
            .and_then(|run| run.get("state"))
            .and_then(Value::as_str)
            && matches!(state, "failed" | "cancelled" | "completed")
        {
            return Err(format!(
                "the practice run ended {state} without parking an approval"
            ));
        }
        if Instant::now() >= deadline {
            return Err("the practice approval did not park".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn status(session: &PracticeSession) -> Value {
    let detail = session
        .client
        .get(
            &format!("/v1/runs/{}/detail", session.run_id),
            Duration::from_secs(5),
        )
        .ok();
    let approvals = session
        .client
        .get("/v1/approvals", Duration::from_secs(5))
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let approval = approvals
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(session.approval_id.as_str()))
        .cloned()
        .unwrap_or(Value::Null);
    let records = detail
        .as_ref()
        .and_then(|detail| detail.get("events"))
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event.get("type").and_then(Value::as_str))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "available": detail.is_some(),
        "run_id": session.run_id,
        "approval_id": session.approval_id,
        "run_state": detail.as_ref().and_then(|detail| detail.get("run")).and_then(|run| run.get("state")).cloned().unwrap_or(Value::Null),
        "decision": approval.get("decision").cloned().unwrap_or(Value::Null),
        "approval_state": approval.get("state").cloned().unwrap_or(Value::Null),
        "records": records,
        "store": session.app_data.join("transcript/events.jsonl").to_string_lossy(),
        "workspace": session.workspace.to_string_lossy(),
        "practice_file": session.workspace.join("practice.txt").to_string_lossy(),
    })
}

fn practice_source() -> Result<PathBuf, String> {
    let name = if cfg!(windows) {
        "hutch-practice-acp.exe"
    } else {
        "hutch-practice-acp"
    };
    crate::daemon_service::find_binary_named(name).ok_or_else(|| {
        format!(
            "The practice engine binary {name} was not found beside the desktop executable or in the workspace target directory. Rebuild it with `cargo build -p hutch-desktop --bin hutch-practice-acp`."
        )
    })
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let (program, args) = digest_command(path);
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
    if !output.status.success() {
        return Err(format!(
            "cannot hash {}: the hash tool failed",
            path.display()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let digest = text
        .split_whitespace()
        .find(|part| part.len() == 64 && part.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| format!("cannot read the hash of {}", path.display()))?;
    Ok(digest)
}

fn digest_command(path: &Path) -> (&'static str, Vec<String>) {
    if cfg!(target_os = "macos") {
        return (
            "shasum",
            vec!["-a".into(), "256".into(), path.display().to_string()],
        );
    }
    if cfg!(target_os = "windows") {
        return (
            "certutil",
            vec![
                "-hashfile".into(),
                path.display().to_string(),
                "SHA256".into(),
            ],
        );
    }
    ("sha256sum", vec![path.display().to_string()])
}
