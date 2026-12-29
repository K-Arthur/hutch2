//! Stops an assistant's agent-browser background process and its Chrome when
//! Hutch cannot close them the normal way: a stalled call, or a Hutch daemon
//! that died with a browser open. agent-browser's background process starts
//! its own session (`setsid`) and Chrome stays in it, so every process in
//! that session is this browser and nothing else.

use std::path::Path;
use std::process::{Command, Stdio};

/// Stops the background process named in `<sockets>/<bot>.pid`, with its
/// whole session, when that process is still running `agent_browser`. A pid
/// file that names any other program is left alone, because the number may
/// have been reused.
pub fn stop_leftover(sockets: &Path, bot_id: &str, agent_browser: &Path) -> bool {
    let pid_file = sockets.join(format!("{bot_id}.pid"));
    let Some(pid) = std::fs::read_to_string(&pid_file)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|pid| *pid > 1)
    else {
        return false;
    };
    if !runs(pid, agent_browser) {
        return false;
    }
    let pid = pid.to_string();
    quiet("pkill", &["-KILL", "-s", &pid]);
    quiet("kill", &["-s", "KILL", &pid]);
    for leftover in ["pid", "sock"] {
        let _ = std::fs::remove_file(sockets.join(format!("{bot_id}.{leftover}")));
    }
    true
}

#[cfg(target_os = "linux")]
fn runs(pid: u32, program: &Path) -> bool {
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    let wanted = program
        .canonicalize()
        .unwrap_or_else(|_| program.to_path_buf());
    exe == wanted
}

#[cfg(not(target_os = "linux"))]
fn runs(pid: u32, program: &Path) -> bool {
    let Some(name) = program.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .stderr(Stdio::null())
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().ends_with(name))
        .unwrap_or(false)
}

fn quiet(program: &str, args: &[&str]) {
    let _ = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_pid_file_that_names_another_program_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("hutch-reap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mut other = Command::new("sleep").arg("30").spawn().expect("sleep");
        std::fs::write(dir.join("alpha.pid"), other.id().to_string()).expect("pid");
        let stopped = stop_leftover(&dir, "alpha", Path::new("/no/such/agent-browser"));
        assert!(!stopped);
        assert!(
            matches!(other.try_wait(), Ok(None)),
            "an unrelated process was stopped"
        );
        let _ = other.kill();
        let _ = other.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_named_program_is_stopped_with_its_whole_session() {
        let dir = std::env::temp_dir().join(format!("hutch-reap-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let sleep = Path::new("/usr/bin/sleep").canonicalize().expect("sleep");
        let leader = Command::new("setsid")
            .args(["-f", sleep.to_str().expect("path"), "30"])
            .status()
            .expect("setsid");
        assert!(leader.success());
        std::thread::sleep(std::time::Duration::from_millis(300));
        let pid = Command::new("pgrep")
            .args(["-n", "-f", &format!("^{} 30$", sleep.display())])
            .output()
            .expect("pgrep");
        let pid = String::from_utf8_lossy(&pid.stdout).trim().to_string();
        std::fs::write(dir.join("alpha.pid"), &pid).expect("pid");
        assert!(stop_leftover(&dir, "alpha", &sleep));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        assert!(
            state.is_empty() || state.contains(") Z"),
            "still running: {state}"
        );
        assert!(!dir.join("alpha.pid").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
