use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct FailureFile {
    pub kind: String,
    pub message: String,
    #[serde(default)]
    pub log_tail: Vec<String>,
    #[serde(default)]
    pub at: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct StatusFile {
    #[serde(default)]
    pub intended: String,
    #[serde(default)]
    pub daemon: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub failure: Option<FailureFile>,
    #[serde(default)]
    pub start_to_ready_ms: Option<u64>,
    #[serde(default)]
    pub last_restart_to_ready_ms: Option<u64>,
    #[serde(default)]
    pub restart_count: u32,
    #[serde(default)]
    pub log_path: Option<String>,
    #[serde(default)]
    pub state_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DaemonView {
    pub state: String,
    pub word: String,
    pub detail: String,
    pub intended: Option<String>,
    pub pid: Option<u32>,
    pub failure: Option<FailureFile>,
    pub log_path: Option<String>,
    pub restart_count: u32,
}

pub fn state_path(app_data: &Path) -> PathBuf {
    app_data.join("state").join("supervisor.json")
}

pub fn read_status(app_data: &Path) -> DaemonView {
    let path = state_path(app_data);
    let log_path = Some(
        app_data
            .join("logs")
            .join("zeroclaw.log")
            .to_string_lossy()
            .to_string(),
    );
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return plain_view(
                "stopped",
                "Engine stopped",
                "The engine has not reported state on this computer yet. Your chats and files are safe.",
                log_path,
            );
        }
        Err(error) => {
            return plain_view(
                "unreachable",
                "Engine unreachable",
                &format!("The engine state file could not be read: {error}"),
                log_path,
            );
        }
    };
    let status: StatusFile = match serde_json::from_str(&text) {
        Ok(status) => status,
        Err(error) => {
            return plain_view(
                "unreachable",
                "Engine unreachable",
                &format!("The engine state file is not valid JSON: {error}"),
                log_path,
            );
        }
    };
    map_status(status, log_path)
}

fn plain_view(state: &str, word: &str, detail: &str, log_path: Option<String>) -> DaemonView {
    StatusContext {
        intended: None,
        pid: None,
        failure: None,
        log_path,
        restart_count: 0,
    }
    .view(state, word, detail)
}

struct StatusContext {
    intended: Option<String>,
    pid: Option<u32>,
    failure: Option<FailureFile>,
    log_path: Option<String>,
    restart_count: u32,
}

impl StatusContext {
    fn view(&self, state: &str, word: &str, detail: &str) -> DaemonView {
        DaemonView {
            state: state.to_string(),
            word: word.to_string(),
            detail: detail.to_string(),
            intended: self.intended.clone(),
            pid: self.pid,
            failure: self.failure.clone(),
            log_path: self.log_path.clone(),
            restart_count: self.restart_count,
        }
    }

    fn running(&self, ms: Option<u64>) -> DaemonView {
        let detail = match ms {
            Some(ms) => format!("The engine answered its initialize handshake in {ms} ms."),
            None => "The engine is ready.".to_string(),
        };
        self.view("running", "Hutch is running", &detail)
    }

    fn starting(&self) -> DaemonView {
        self.view(
            "starting",
            "Hutch is starting",
            "The engine is starting and has not answered yet.",
        )
    }

    fn restarting_with_failure(&self) -> DaemonView {
        let message = self
            .failure
            .as_ref()
            .map(|item| item.message.clone())
            .unwrap_or_default();
        self.view(
            "crashed",
            "Engine crashed, restarting",
            &format!("The engine exited unexpectedly and is restarting. {message}"),
        )
    }

    fn restarting(&self) -> DaemonView {
        self.view(
            "restarting",
            "Hutch is restarting",
            "The engine is restarting after an exit.",
        )
    }

    fn stopping(&self) -> DaemonView {
        self.view("stopping", "Hutch is stopping", "The engine is stopping.")
    }

    fn stopped(&self) -> DaemonView {
        self.view(
            "stopped",
            "Engine stopped",
            "The engine was stopped deliberately. Your chats, files and rules are safe.",
        )
    }

    fn failed(&self) -> DaemonView {
        let detail = self
            .failure
            .as_ref()
            .map(|item| format!("{} ({}).", item.message, item.kind))
            .unwrap_or_else(|| "The engine failed without a recorded reason.".to_string());
        self.view("crashed", "Engine crashed", &detail)
    }

    fn unknown(&self, state: &str) -> DaemonView {
        self.view(
            "unreachable",
            "Engine unreachable",
            &format!("The engine reports an unknown state: {state}."),
        )
    }
}

fn map_status(status: StatusFile, log_path: Option<String>) -> DaemonView {
    let context = StatusContext {
        intended: Some(status.intended.clone()),
        pid: status.pid,
        failure: status.failure.clone(),
        log_path,
        restart_count: status.restart_count,
    };
    match status.daemon.as_str() {
        "ready" if context.pid.is_some_and(pid_alive) => context.running(status.start_to_ready_ms),
        "starting" if context.pid.is_some_and(pid_alive) => context.starting(),
        "restarting" if context.failure.is_some() => context.restarting_with_failure(),
        "restarting" => context.restarting(),
        "stopping" => context.stopping(),
        "stopped" => context.stopped(),
        "failed" => context.failed(),
        other => context.unknown(other),
    }
}

#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn pid_alive(pid: u32) -> bool {
    let output = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output();
    output
        .ok()
        .map(|result| {
            let text = String::from_utf8_lossy(&result.stdout);
            text.contains(&pid.to_string()) && !text.contains("No tasks")
        })
        .unwrap_or(false)
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "windows"
)))]
fn pid_alive(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hutch-status-{stamp}"));
        std::fs::create_dir_all(dir.join("state")).unwrap();
        dir
    }

    fn write(dir: &Path, body: &str) {
        std::fs::write(state_path(dir), body).unwrap();
    }

    #[test]
    fn missing_file_is_stopped() {
        let dir = temp_dir();
        let view = read_status(&dir);
        assert_eq!(view.state, "stopped");
        assert_eq!(view.word, "Engine stopped");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_is_crashed_not_stopped() {
        let dir = temp_dir();
        write(
            &dir,
            r#"{"intended":"running","daemon":"failed","pid":null,"failure":{"kind":"unexpected_exit","message":"daemon exited unexpectedly","log_tail":["line"],"at":"now"}}"#,
        );
        let view = read_status(&dir);
        assert_eq!(view.state, "crashed");
        assert_eq!(view.word, "Engine crashed");
        assert_eq!(view.failure.unwrap().kind, "unexpected_exit");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restarting_with_failure_is_crashed() {
        let dir = temp_dir();
        write(
            &dir,
            r#"{"intended":"running","daemon":"restarting","pid":null,"failure":{"kind":"unexpected_exit","message":"daemon exited unexpectedly","log_tail":[],"at":"now"}}"#,
        );
        let view = read_status(&dir);
        assert_eq!(view.state, "crashed");
        assert_eq!(view.word, "Engine crashed, restarting");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dead_pid_is_unreachable() {
        let dir = temp_dir();
        write(
            &dir,
            r#"{"intended":"running","daemon":"ready","pid":999999,"failure":null}"#,
        );
        let view = read_status(&dir);
        assert_eq!(view.state, "unreachable");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ready_with_current_pid_is_running() {
        let dir = temp_dir();
        write(
            &dir,
            &format!(
                r#"{{"intended":"running","daemon":"ready","pid":{},"failure":null,"start_to_ready_ms":28}}"#,
                std::process::id()
            ),
        );
        let view = read_status(&dir);
        assert_eq!(view.state, "running");
        assert_eq!(view.word, "Hutch is running");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn malformed_file_is_unreachable() {
        let dir = temp_dir();
        write(&dir, "{not json");
        let view = read_status(&dir);
        assert_eq!(view.state, "unreachable");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
