use std::path::Path;

use crate::json::Json;
use crate::supervisor::{DaemonState, Failure, Status};

pub(crate) fn to_json(status: &Status) -> Json {
    let (state, word, detail) = classify(status);
    Json::object(vec![
        ("state", Json::string(state)),
        ("word", Json::string(word)),
        ("detail", Json::string(detail)),
        ("intended", Json::string(status.intended.as_str())),
        ("pid", Json::from(status.pid)),
        (
            "failure",
            match &status.failure {
                Some(failure) => failure_json(failure),
                None => Json::Null,
            },
        ),
        ("log_path", Json::string(status.log_path.to_string_lossy())),
        ("restart_count", Json::from(status.restart_count)),
    ])
}

fn classify(status: &Status) -> (&'static str, &'static str, String) {
    match status.daemon {
        DaemonState::Ready if status.pid.is_some_and(pid_alive) => {
            let detail = match status.start_to_ready_ms {
                Some(ms) => format!("The engine answered its initialize handshake in {ms} ms."),
                None => "The engine is ready.".to_string(),
            };
            ("running", "Hutch is running", detail)
        }
        DaemonState::Ready => (
            "unreachable",
            "Engine unreachable",
            "The engine reports ready but its process is gone.".to_string(),
        ),
        DaemonState::Starting if status.pid.is_some_and(pid_alive) => (
            "starting",
            "Hutch is starting",
            "The engine is starting and has not answered yet.".to_string(),
        ),
        DaemonState::Starting => (
            "unreachable",
            "Engine unreachable",
            "The engine is starting but its process is gone.".to_string(),
        ),
        DaemonState::Restarting => {
            let message = status
                .failure
                .as_ref()
                .map(|failure| failure.message.clone())
                .unwrap_or_default();
            (
                "crashed",
                "Engine crashed, restarting",
                format!("The engine exited unexpectedly and is restarting. {message}"),
            )
        }
        DaemonState::Stopping => (
            "stopping",
            "Hutch is stopping",
            "The engine is stopping.".to_string(),
        ),
        DaemonState::Stopped => (
            "stopped",
            "Engine stopped",
            "The engine was stopped deliberately. Your chats, files and rules are safe."
                .to_string(),
        ),
        DaemonState::Failed => {
            let detail = status
                .failure
                .as_ref()
                .map(|failure| format!("{} ({}).", failure.message, failure.kind.as_str()))
                .unwrap_or_else(|| "The engine failed without a recorded reason.".to_string());
            ("crashed", "Engine crashed", detail)
        }
    }
}

fn failure_json(failure: &Failure) -> Json {
    Json::object(vec![
        ("kind", Json::string(failure.kind.as_str())),
        ("message", Json::string(&failure.message)),
        (
            "log_tail",
            Json::Array(failure.log_tail.iter().map(Json::from).collect()),
        ),
        ("at", Json::string(&failure.at)),
    ])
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
    use crate::supervisor::{FailureKind, IntendedState, RunRecord, Status};
    use std::path::PathBuf;

    fn status(daemon: DaemonState, pid: Option<u32>, failure: Option<Failure>) -> Status {
        Status {
            intended: IntendedState::Running,
            daemon,
            pid,
            failure,
            active_run: None,
            runs: Vec::<RunRecord>::new(),
            start_to_ready_ms: Some(28),
            last_restart_to_ready_ms: None,
            restart_count: 0,
            log_path: PathBuf::from("/tmp/zeroclaw.log"),
            installed: None,
            state_error: None,
        }
    }

    #[test]
    fn ready_with_the_current_process_is_running() {
        let view = to_json(&status(DaemonState::Ready, Some(std::process::id()), None));
        assert_eq!(view.get("state").and_then(Json::as_str), Some("running"));
        assert_eq!(
            view.get("detail").and_then(Json::as_str),
            Some("The engine answered its initialize handshake in 28 ms.")
        );
    }

    #[test]
    fn failed_is_crashed_not_stopped() {
        let failure = Failure {
            kind: FailureKind::UnexpectedExit,
            message: "daemon exited unexpectedly".to_string(),
            log_tail: vec!["line".to_string()],
            at: "now".to_string(),
        };
        let view = to_json(&status(DaemonState::Failed, None, Some(failure)));
        assert_eq!(view.get("state").and_then(Json::as_str), Some("crashed"));
        assert_eq!(
            view.get("failure")
                .and_then(|failure| failure.get("kind"))
                .and_then(Json::as_str),
            Some("unexpected_exit")
        );
    }

    #[test]
    fn stopped_has_no_failure() {
        let view = to_json(&status(DaemonState::Stopped, None, None));
        assert_eq!(view.get("state").and_then(Json::as_str), Some("stopped"));
        assert_eq!(view.get("failure"), Some(&Json::Null));
    }

    #[test]
    fn restarting_with_a_failure_is_crashed() {
        let failure = Failure {
            kind: FailureKind::UnexpectedExit,
            message: "daemon exited unexpectedly".to_string(),
            log_tail: Vec::new(),
            at: "now".to_string(),
        };
        let view = to_json(&status(DaemonState::Restarting, None, Some(failure)));
        assert_eq!(view.get("state").and_then(Json::as_str), Some("crashed"));
    }
}
