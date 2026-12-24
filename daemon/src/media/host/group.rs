//! Process-group isolation for the media host.
//!
//! The host spawns FFmpeg as its own child. A plain `Child::kill` on the host
//! is a SIGKILL that runs no destructors, so FFmpeg would be orphaned and keep
//! encoding into a directory the daemon is about to delete. The host therefore
//! runs in its own process group and every forced kill takes the whole group.

use std::process::{Child, Command};

/// Put the host (and everything it spawns) in a process group of its own so a
/// forced kill can reach FFmpeg. A no-op where process groups do not exist.
pub fn isolate(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// SIGKILL the host's whole process group, then the host itself, then reap it.
/// Safe to call on a host that has already exited; never panics.
pub fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// `child_pid` is also the group id because `isolate` made it the group leader.
/// The group id stays reserved until every member is gone, even if the leader
/// is already a zombie, so the id cannot name an unrelated process here.
#[cfg(unix)]
fn kill_group(child_pid: u32) {
    let target = format!("-{child_pid}");
    let _ = Command::new("kill")
        .args(["-s", "KILL", "--", &target])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    fn alive(pid: u32) -> bool {
        // A zombie still has a /proc entry; its state letter is `Z`.
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|stat| {
                stat.rsplit(')')
                    .next()
                    .and_then(|rest| rest.split_whitespace().next())
                    .is_some_and(|state| state != "Z")
            })
            .unwrap_or(false)
    }

    fn wait_gone(pid: u32) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if !alive(pid) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        !alive(pid)
    }

    /// A stand-in host: a shell that starts a long-lived grandchild (the
    /// FFmpeg stand-in), prints its pid and then waits on it.
    fn spawn_tree(isolated: bool) -> (Child, u32) {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 300 & echo $!; wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if isolated {
            isolate(&mut command);
        }
        let mut child = command.spawn().expect("spawn stand-in host");
        let stdout = child.stdout.take().expect("host stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("grandchild pid line");
        let pid = line.trim().parse().expect("grandchild pid");
        (child, pid)
    }

    #[test]
    fn plain_kill_orphans_the_grandchild_which_is_the_bug_this_module_fixes() {
        let (mut child, grandchild) = spawn_tree(false);
        let _ = child.kill();
        let _ = child.wait();
        let survived = !wait_gone(grandchild);
        // Clean up the demonstration orphan whatever the outcome.
        let _ = Command::new("kill")
            .args(["-s", "KILL", &grandchild.to_string()])
            .status();
        assert!(
            survived,
            "baseline: a plain host kill leaves the grandchild"
        );
    }

    #[test]
    fn kill_tree_takes_the_isolated_hosts_children_with_it() {
        let (mut child, grandchild) = spawn_tree(true);
        assert!(alive(grandchild), "grandchild must start alive");
        kill_tree(&mut child);
        assert!(
            wait_gone(grandchild),
            "grandchild {grandchild} was orphaned"
        );
    }

    #[test]
    fn kill_tree_is_safe_on_an_already_exited_host() {
        let mut command = Command::new("true");
        isolate(&mut command);
        let mut child = command.spawn().expect("spawn true");
        let _ = child.wait();
        kill_tree(&mut child);
    }
}
