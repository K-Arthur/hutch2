//! Fetching skill files from a git repository at one commit, without running
//! anything from it. Hutch fetches into a bare repository it owns (no
//! checkout, so no hooks, filters, attributes or symlinks are ever applied),
//! reads the tree and the blobs it needs, and throws the repository away.
//! Only `https` is allowed, the repository's own config and the user's git
//! config are ignored, credentials are never prompted for, blobs over the
//! skill file limit are not downloaded, and redirects are not followed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::limits::MAX_FILE_BYTES;

const FETCH_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// `https://host/owner/repo` (an optional `.git` is kept as given).
    pub repo: String,
    /// A full commit id, or a branch or tag name resolved at fetch time.
    pub reference: String,
}

pub struct Fetched {
    pub spec: Spec,
    pub commit: String,
    git_dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub mode: String,
    pub kind: String,
    pub object: String,
}

pub fn is_commit_id(value: &str) -> bool {
    value.len() == 40 && value.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn validate(spec: &Spec) -> Result<(), String> {
    let target = crate::mcp::net_guard::parse_target(&spec.repo)?;
    if target.origin.scheme != "https" {
        return Err("a skill source must be an https repository".to_string());
    }
    crate::mcp::net_guard::admit(&target, false)?;
    let reference = &spec.reference;
    let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/');
    if reference.is_empty()
        || reference.starts_with(['-', '/'])
        || reference.contains("..")
        || !reference.chars().all(valid)
    {
        return Err(format!("{reference:?} is not a commit id, branch or tag"));
    }
    Ok(())
}

fn git(git_dir: &Path, home: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .env_clear()
        .envs(crate::mcp::stdio_env::base_env())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_DIR", git_dir)
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "http.followRedirects=false",
            "-c",
            "credential.helper=",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .stdin(Stdio::null());
    command
}

fn run(mut command: Command, label: &str) -> Result<Vec<u8>, String> {
    let output = command.output().map_err(|error| {
        format!("cannot run git for {label}: {error} (git is needed to fetch skills)")
    })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr
        .lines()
        .rfind(|l| !l.trim().is_empty() && !l.starts_with("warning:"))
        .unwrap_or("unknown error");
    Err(format!("git {label} failed: {}", line.trim()))
}

/// Fetch `spec` at depth 1 into `work/source.git`.
pub fn fetch(spec: &Spec, work: &Path) -> Result<Fetched, String> {
    validate(spec)?;
    let git_dir = work.join("source.git");
    std::fs::create_dir_all(&git_dir).map_err(|e| format!("cannot prepare a fetch: {e}"))?;
    let mut init = git(&git_dir, work);
    init.args(["init", "-q", "--bare"]);
    run(init, "init")?;
    let filter = format!("blob:limit={MAX_FILE_BYTES}");
    for (key, value) in [
        ("remote.origin.url", spec.repo.as_str()),
        ("remote.origin.promisor", "true"),
        ("remote.origin.partialclonefilter", filter.as_str()),
    ] {
        let mut config = git(&git_dir, work);
        config.args(["config", key, value]);
        run(config, "config")?;
    }
    let mut command = git(&git_dir, work);
    command.args(["fetch", "-q", "--depth", "1", "--no-tags"]);
    command.arg(format!("--filter={filter}"));
    command.args(["origin", &spec.reference]);
    run_with_timeout(command)?;
    let mut head = git(&git_dir, work);
    head.args(["rev-parse", "FETCH_HEAD^{commit}"]);
    let commit = String::from_utf8_lossy(&run(head, "rev-parse")?)
        .trim()
        .to_string();
    if !is_commit_id(&commit) {
        return Err("the fetch did not produce a commit".to_string());
    }
    if is_commit_id(&spec.reference) && !commit.eq_ignore_ascii_case(&spec.reference) {
        return Err("the fetched commit is not the one asked for".to_string());
    }
    Ok(Fetched {
        spec: spec.clone(),
        commit,
        git_dir,
    })
}

fn run_with_timeout(mut command: Command) -> Result<(), String> {
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run git: {error} (git is needed to fetch skills)"))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.success() {
                return Ok(());
            }
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                use std::io::Read as _;
                let _ = pipe.read_to_string(&mut stderr);
            }
            let line = stderr
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or("unknown error");
            return Err(format!("git fetch failed: {}", line.trim()));
        }
        if started.elapsed() > FETCH_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("git fetch took too long".to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Fetched {
    /// A repository already on disk, for tests of everything after the fetch.
    #[cfg(test)]
    pub fn local(git_dir: &Path, commit: &str) -> Self {
        Self {
            spec: Spec {
                repo: "https://example.invalid/test/skills".to_string(),
                reference: commit.to_string(),
            },
            commit: commit.to_string(),
            git_dir: git_dir.to_path_buf(),
        }
    }

    fn command(&self) -> Command {
        let home = self.git_dir.parent().unwrap_or(&self.git_dir);
        git(&self.git_dir, home)
    }

    /// Every entry under `prefix` (recursively), as the commit records it.
    pub fn tree(&self, prefix: &str) -> Result<Vec<TreeEntry>, String> {
        let mut command = self.command();
        command.args(["ls-tree", "-r", "-z", &self.commit, "--"]);
        if !prefix.is_empty() {
            command.arg(prefix);
        }
        let bytes = run(command, "ls-tree")?;
        let text = String::from_utf8(bytes).map_err(|_| "a file name is not UTF-8".to_string())?;
        text.split('\0')
            .filter(|line| !line.is_empty())
            .map(parse_tree_line)
            .collect()
    }

    /// git's report of a good signature on the fetched commit from a key in
    /// `allowed_signers`, or `None` for no signature, an untrusted one or a
    /// machine without ssh-keygen.
    pub fn verify_commit(&self, allowed_signers: &Path) -> Option<String> {
        let mut command = self.command();
        command
            .args(["-c", "gpg.format=ssh", "-c", "gpg.ssh.program=ssh-keygen"])
            .arg("-c")
            .arg(format!(
                "gpg.ssh.allowedSignersFile={}",
                allowed_signers.display()
            ))
            .args(["verify-commit", &self.commit]);
        let output = command.output().ok()?;
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        (output.status.success() && stderr.contains("Good \"git\" signature for "))
            .then_some(stderr)
    }

    /// One file's bytes, refusing anything over the skill file limit.
    pub fn blob(&self, object: &str) -> Result<Vec<u8>, String> {
        let mut size = self.command();
        size.args(["cat-file", "-s", object]);
        let size = run(size, "cat-file")
            .map_err(|_| format!("a file is larger than {MAX_FILE_BYTES} bytes or missing"))?;
        let size: usize = String::from_utf8_lossy(&size)
            .trim()
            .parse()
            .unwrap_or(usize::MAX);
        if size > MAX_FILE_BYTES {
            return Err(format!("a file is larger than {MAX_FILE_BYTES} bytes"));
        }
        let mut read = self.command();
        read.args(["cat-file", "blob", object]);
        run(read, "cat-file")
    }
}

fn parse_tree_line(line: &str) -> Result<TreeEntry, String> {
    let (meta, path) = line
        .split_once('\t')
        .ok_or_else(|| "unreadable tree entry".to_string())?;
    let mut parts = meta.split(' ');
    let (Some(mode), Some(kind), Some(object)) = (parts.next(), parts.next(), parts.next()) else {
        return Err("unreadable tree entry".to_string());
    };
    Ok(TreeEntry {
        path: path.to_string(),
        mode: mode.to_string(),
        kind: kind.to_string(),
        object: object.to_string(),
    })
}

/// Folders that hold a `SKILL.md`, as paths relative to the repository root;
/// `.` is a repository that is itself one skill.
pub fn skill_folders(entries: &[TreeEntry]) -> Vec<String> {
    let mut folders: Vec<String> = entries
        .iter()
        .filter_map(|entry| entry.path.strip_suffix("SKILL.md"))
        .map(|dir| match dir.trim_end_matches('/') {
            "" => ".".to_string(),
            dir => dir.to_string(),
        })
        .collect();
    folders.sort();
    folders.dedup();
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_must_be_https_with_a_plain_reference() {
        let spec = |repo: &str, reference: &str| Spec {
            repo: repo.to_string(),
            reference: reference.to_string(),
        };
        assert!(validate(&spec("https://93.184.216.34/o/r", "main")).is_ok());
        assert!(validate(&spec("http://93.184.216.34/o/r", "main")).is_err());
        assert!(validate(&spec("https://169.254.169.254/o/r", "main")).is_err());
        assert!(validate(&spec("https://u:p@93.184.216.34/o/r", "main")).is_err());
        for bad in ["", "--upload-pack=x", "a..b", "a b", "/abs"] {
            assert!(
                validate(&spec("https://93.184.216.34/o/r", bad)).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn reads_tree_lines_and_finds_skill_folders() {
        let entry = parse_tree_line("100644 blob abc\tskills/a/SKILL.md").unwrap();
        assert_eq!(entry.mode, "100644");
        assert_eq!(entry.path, "skills/a/SKILL.md");
        let entries = vec![
            entry,
            parse_tree_line("100644 blob def\tskills/a/references/x.md").unwrap(),
            parse_tree_line("100644 blob 123\tskills/b/SKILL.md").unwrap(),
            parse_tree_line("100644 blob 456\tSKILL.md").unwrap(),
        ];
        assert_eq!(skill_folders(&entries), vec![".", "skills/a", "skills/b"]);
    }
}
