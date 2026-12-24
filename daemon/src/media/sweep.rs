//! Crash-debris sweep for render scratch space.
//!
//! Cooperative cleanup (cancel, timeout, shutdown, `Drop`) removes a job's
//! scratch directory and its workspace temp output. A power loss, an OOM kill
//! or `kill -9` of the daemon skips all of that, so each running job leaves an
//! `owner` journal naming the daemon pid and the temp output it may have
//! written. The first render submitted after a restart removes the scratch of
//! jobs whose daemon is gone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const OWNER_FILE: &str = "owner";
const JOB_PREFIX: &str = "job-";
/// A scratch dir with no readable journal is only reclaimed once this old.
const UNJOURNALED_AFTER: Duration = Duration::from_secs(60 * 60);

fn scratch_root(app_data: &Path) -> PathBuf {
    app_data.join("media").join("tmp")
}

/// Record that this daemon owns `temp_dir` and may write `temp_output`.
pub fn claim(temp_dir: &Path, temp_output: &Path) -> io::Result<()> {
    fs::create_dir_all(temp_dir)?;
    fs::write(
        temp_dir.join(OWNER_FILE),
        format!("{}\n{}\n", std::process::id(), temp_output.display()),
    )
}

/// Remove scratch left by dead daemons. Returns how many job dirs were removed.
pub fn sweep(app_data: &Path) -> usize {
    let Ok(entries) = fs::read_dir(scratch_root(app_data)) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let is_dir = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
        if !name.starts_with(JOB_PREFIX) || !is_dir || !is_stale(&path) {
            continue;
        }
        remove_journaled_output(&path, &name);
        if fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn is_stale(dir: &Path) -> bool {
    match read_journal(dir) {
        Some((pid, _)) => pid != std::process::id() && !pid_alive(pid),
        None => fs::metadata(dir)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age >= UNJOURNALED_AFTER),
    }
}

fn read_journal(dir: &Path) -> Option<(u32, PathBuf)> {
    let text = fs::read_to_string(dir.join(OWNER_FILE)).ok()?;
    let mut lines = text.lines();
    let pid = lines.next()?.trim().parse().ok()?;
    let output = PathBuf::from(lines.next()?.trim());
    Some((pid, output))
}

/// Delete the journaled temp output only if it is exactly the file this job
/// would have created: `.{job-id}.tmp.mp4`, a regular file, not a symlink.
fn remove_journaled_output(dir: &Path, job_id: &str) {
    let Some((_, output)) = read_journal(dir) else {
        return;
    };
    let expected = format!(".{job_id}.tmp.mp4");
    let named_right = output
        .file_name()
        .is_some_and(|name| name.to_string_lossy() == expected);
    let regular = fs::symlink_metadata(&output).is_ok_and(|meta| meta.is_file());
    if named_right && regular {
        let _ = fs::remove_file(&output);
    }
}

#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Without a liveness probe, never claim a daemon is dead.
#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// Above any real pid (Linux caps `pid_max` at 4,194,304).
    const DEAD_PID: u32 = 4_000_000_000;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root =
                std::env::temp_dir().join(format!("hutch-sweep-{}-{id}", std::process::id()));
            fs::create_dir_all(root.join("workspace")).unwrap();
            fs::create_dir_all(scratch_root(&root)).unwrap();
            Self(root)
        }

        fn job(&self, id: &str, owner_pid: Option<u32>, output: &str) -> (PathBuf, PathBuf) {
            let dir = scratch_root(&self.0).join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("partial.tmp"), b"x").unwrap();
            let output = self.0.join("workspace").join(output);
            fs::write(&output, b"partial").unwrap();
            if let Some(pid) = owner_pid {
                fs::write(
                    dir.join(OWNER_FILE),
                    format!("{pid}\n{}\n", output.display()),
                )
                .unwrap();
            }
            (dir, output)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn removes_scratch_and_temp_output_of_a_dead_daemon() {
        let scratch = Scratch::new();
        let (dir, output) = scratch.job("job-1-1", Some(DEAD_PID), ".job-1-1.tmp.mp4");
        assert_eq!(sweep(&scratch.0), 1);
        assert!(!dir.exists(), "scratch dir must be removed");
        assert!(!output.exists(), "journaled temp output must be removed");
    }

    #[test]
    fn keeps_jobs_owned_by_this_process_or_any_live_one() {
        let scratch = Scratch::new();
        let (mine, my_output) =
            scratch.job("job-2-1", Some(std::process::id()), ".job-2-1.tmp.mp4");
        assert_eq!(sweep(&scratch.0), 0);
        assert!(mine.exists() && my_output.exists());
    }

    #[test]
    fn refuses_to_delete_a_journaled_path_that_is_not_the_jobs_temp_output() {
        let scratch = Scratch::new();
        let (dir, precious) = scratch.job("job-3-1", Some(DEAD_PID), "final-cut.mp4");
        assert_eq!(sweep(&scratch.0), 1);
        assert!(!dir.exists());
        assert!(precious.exists(), "a user file must never be swept");
    }

    #[test]
    fn leaves_unrecognised_entries_and_recent_unjournaled_dirs_alone() {
        let scratch = Scratch::new();
        let stranger = scratch_root(&scratch.0).join("not-a-job");
        fs::create_dir_all(&stranger).unwrap();
        let (recent, _) = scratch.job("job-4-1", None, ".job-4-1.tmp.mp4");
        assert_eq!(sweep(&scratch.0), 0);
        assert!(stranger.exists() && recent.exists());
    }

    #[test]
    fn claim_writes_a_journal_the_sweep_understands() {
        let scratch = Scratch::new();
        let dir = scratch_root(&scratch.0).join("job-5-1");
        let output = scratch.0.join("workspace").join(".job-5-1.tmp.mp4");
        claim(&dir, &output).unwrap();
        let (pid, journaled) = read_journal(&dir).expect("journal");
        assert_eq!(pid, std::process::id());
        assert_eq!(journaled, output);
    }

    #[test]
    fn missing_scratch_root_is_not_an_error() {
        assert_eq!(sweep(Path::new("/nonexistent/hutch-app-data")), 0);
    }
}
