//! The browser backend Hutch runs: one pinned agent-browser binary and one
//! Chrome, copied into Hutch's data folder by `hutch-daemon computer install`
//! and hash-checked every time a session starts, the way the ZeroClaw pin is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::locked;
use crate::json::{self, Json};
use crate::sha256::sha256_file;
use crate::versions::COMPUTER_BACKEND_VERSION;

/// agent-browser builds Hutch accepts, by platform: the upstream npm release
/// of that version (`@agent-browser/cli-<platform>`), whose binary is the
/// project's own GitHub release build.
pub struct Pin {
    pub version: &'static str,
    pub platform: &'static str,
    pub sha256: &'static str,
}

pub const PINS: &[Pin] = &[Pin {
    version: crate::versions::AGENT_BROWSER_VERSION,
    platform: "linux-x64-gnu",
    sha256: "02a8212b11c45807eea77cee4dd3cd394f5b7574106d3b7f9d289fc23b934603",
}];

pub fn platform() -> &'static str {
    if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        "linux-x64-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-arm64-gnu"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "darwin-arm64"
    } else if cfg!(target_os = "macos") {
        "darwin-x64"
    } else if cfg!(target_os = "windows") {
        "win32-x64-msvc"
    } else {
        "unknown"
    }
}

pub fn pin() -> Result<&'static Pin, String> {
    PINS.iter()
        .find(|pin| pin.platform == platform())
        .ok_or_else(|| {
            format!(
                "browser use has no pinned agent-browser build for {} yet",
                platform()
            )
        })
}

pub fn computer_dir(app_data: &Path) -> PathBuf {
    app_data.join("computer")
}

fn record_path(app_data: &Path) -> PathBuf {
    computer_dir(app_data).join("backend.json")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backend {
    pub agent_browser: PathBuf,
    pub chrome: PathBuf,
    pub chrome_sha256: String,
    pub chrome_size: u64,
}

/// Chrome's size and modification time, a quick check that it is the file
/// that was installed. The full SHA-256 is checked by `verify_chrome`.
fn chrome_stamp(path: &Path) -> Result<(u64, u64), String> {
    let meta = std::fs::metadata(path)
        .map_err(|error| format!("Chrome at {} cannot be read: {error}", path.display()))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| age.as_secs())
        .unwrap_or(0);
    Ok((meta.len(), modified))
}

/// The installed backend, checked: agent-browser hashes to the pin, and
/// Chrome has the size and modification time it had when it was installed.
/// Chrome is a 300 MB file, so its full SHA-256 is checked by `verify_chrome`
/// once per daemon start rather than for every session.
pub fn load(app_data: &Path) -> Result<Backend, String> {
    let installed = Installed::read(app_data)?;
    installed.check_helper()?;
    installed.check_chrome_stamp()?;
    Ok(installed.backend)
}

/// The install record, read without checking the files it names, so the
/// diagnostics screen can say which part needs the person.
pub struct Installed {
    pub backend: Backend,
    chrome_modified: u64,
}

impl Installed {
    pub fn read(app_data: &Path) -> Result<Self, String> {
        pin()?;
        let path = record_path(app_data);
        let text = std::fs::read_to_string(&path).map_err(|_| {
            "browser use is not installed; run `hutch-daemon computer install`".to_string()
        })?;
        let record = json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        let field = |name: &str| {
            record
                .get(name)
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        };
        if field("schema_version") != COMPUTER_BACKEND_VERSION {
            return Err(format!("{} has an unknown schema version", path.display()));
        }
        let number = |name: &str| record.get(name).and_then(Json::as_u64).unwrap_or(0);
        Ok(Self {
            backend: Backend {
                agent_browser: PathBuf::from(field("agent_browser")),
                chrome: PathBuf::from(field("chrome")),
                chrome_sha256: field("chrome_sha256"),
                chrome_size: number("chrome_size"),
            },
            chrome_modified: number("chrome_modified"),
        })
    }

    /// agent-browser still hashes to the pin.
    pub fn check_helper(&self) -> Result<(), String> {
        check_hash(&self.backend.agent_browser, pin()?.sha256, "agent-browser")
    }

    /// Chrome has the size and modification time it had at install.
    pub fn check_chrome_stamp(&self) -> Result<(), String> {
        let chrome = &self.backend.chrome;
        if chrome_stamp(chrome)? != (self.backend.chrome_size, self.chrome_modified) {
            return Err(format!(
                "Chrome at {} changed since it was installed; reinstall browser use",
                chrome.display()
            ));
        }
        Ok(())
    }
}

/// The full check of Chrome against the SHA-256 recorded at install.
pub fn verify_chrome(backend: &Backend) -> Result<(), String> {
    check_hash(&backend.chrome, &backend.chrome_sha256, "Chrome")
}

fn check_hash(path: &Path, expected: &str, what: &str) -> Result<(), String> {
    let actual = sha256_file(path)
        .map_err(|error| format!("{what} at {} cannot be read: {error}", path.display()))?;
    if actual != expected {
        return Err(format!(
            "{what} at {} does not match the installed build (sha256 {actual}); reinstall browser use",
            path.display()
        ));
    }
    Ok(())
}

/// Copies agent-browser into the data folder after checking it against the
/// pin, and records Chrome's path and hash. Chrome stays where it is: it is a
/// folder of files, not one binary.
pub fn install(app_data: &Path, source: &Path, chrome: &Path) -> Result<Backend, String> {
    let pin = pin()?;
    check_hash(source, pin.sha256, "agent-browser")?;
    let chrome = std::fs::canonicalize(chrome)
        .map_err(|error| format!("Chrome at {} cannot be read: {error}", chrome.display()))?;
    let chrome_sha256 = sha256_file(&chrome).map_err(|error| error.to_string())?;
    let (chrome_size, chrome_modified) = chrome_stamp(&chrome)?;
    let bin = computer_dir(app_data).join("bin");
    std::fs::create_dir_all(&bin).map_err(|error| error.to_string())?;
    let target = bin.join(format!("agent-browser-{}", pin.version));
    std::fs::copy(source, &target)
        .map_err(|error| format!("cannot copy agent-browser: {error}"))?;
    set_mode(&target, 0o755)?;
    check_hash(&target, pin.sha256, "agent-browser")?;
    let record = Json::object(vec![
        ("schema_version", Json::string(COMPUTER_BACKEND_VERSION)),
        ("agent_browser_version", Json::string(pin.version)),
        ("agent_browser", Json::string(target.to_string_lossy())),
        ("chrome", Json::string(chrome.to_string_lossy())),
        ("chrome_sha256", Json::string(&chrome_sha256)),
        ("chrome_size", Json::from(chrome_size)),
        ("chrome_modified", Json::from(chrome_modified)),
    ]);
    crate::supervisor::paths::write_atomic(&record_path(app_data), &format!("{record}\n"))
        .map_err(|error| format!("cannot record the browser backend: {error}"))?;
    load(app_data)
}

pub fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|error| format!("cannot set the mode of {}: {error}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// Chrome hashes verified in this process, keyed by path and expected digest.
/// One daemon has one Computer, so this is the once-per-daemon check; tests
/// and tools that open several Computers in one process share the reading.
fn chrome_cache() -> &'static Mutex<HashMap<PathBuf, String>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn chrome_cached(path: &Path, expected: &str) -> bool {
    locked(chrome_cache())
        .get(path)
        .is_some_and(|hash| hash == expected)
}

pub fn remember_chrome(path: &Path, expected: &str) {
    locked(chrome_cache()).insert(path.to_path_buf(), expected.to_string());
}

pub fn forget_chrome(path: &Path) {
    locked(chrome_cache()).remove(path);
}

/// agent-browser refuses a session socket path longer than this many bytes.
const MAX_SOCKET_PATH: usize = 103;

fn socket_path_len(dir: &Path, bot_id: &str) -> usize {
    dir.join(format!("{bot_id}.sock")).as_os_str().len()
}

/// Where one browser session's Unix socket files live. The app-data folder is
/// preferred; when its path plus the assistant id would exceed agent-browser's
/// socket limit, a short private folder in the runtime directory (or temp) is
/// used so a deep data folder does not stop browser use.
pub(super) fn socket_dir(app_data: &Path, bot_id: &str) -> Result<PathBuf, String> {
    let preferred = computer_dir(app_data).join("run");
    if socket_path_len(&preferred, bot_id) <= MAX_SOCKET_PATH {
        return private_dir(&preferred);
    }
    let hash = crate::sha256::sha256_hex(format!("{}:{bot_id}", app_data.display()).as_bytes());
    let name = format!("hutch-b-{}", &hash[..12]);
    let mut roots = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
    {
        roots.push(runtime);
    }
    roots.push(std::env::temp_dir());
    for root in roots {
        let candidate = root.join(&name);
        if socket_path_len(&candidate, bot_id) <= MAX_SOCKET_PATH {
            return private_dir(&candidate);
        }
    }
    Err(format!(
        "no socket folder is short enough for assistant {bot_id}; set XDG_RUNTIME_DIR or shorten the data folder"
    ))
}

/// A private folder: created if missing, mode 0700. A symbolic link where a
/// plain directory belongs is refused, so a planted link cannot redirect a
/// profile, log or download outside Hutch's data folder.
pub fn private_dir(path: &Path) -> Result<PathBuf, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => {
            return Err(format!("{} is not a plain directory", path.display()));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(path)
                .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
        }
        Err(error) => {
            return Err(format!("cannot inspect {}: {error}", path.display()));
        }
    }
    set_mode(path, 0o700)?;
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_binary_that_is_not_the_pinned_build_is_never_installed() {
        let dir = std::env::temp_dir().join(format!("hutch-computer-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let fake = dir.join("agent-browser");
        std::fs::write(&fake, b"not the pinned build").expect("fake");
        let refused = install(&dir, &fake, &fake).expect_err("refused");
        assert!(
            refused.contains("does not match") || refused.contains("no pinned"),
            "{refused}"
        );
        assert!(!dir.join("computer/backend.json").exists());
        let missing = load(&dir).expect_err("not installed");
        assert!(
            missing.contains("not installed") || missing.contains("no pinned"),
            "{missing}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_deep_data_folder_still_gets_a_short_socket_path() {
        let long = std::env::temp_dir().join(format!(
            "hutch-deep-{}-{}",
            std::process::id(),
            "a".repeat(120)
        ));
        let dir = socket_dir(&long, "shopper").expect("short socket dir");
        assert!(
            socket_path_len(&dir, "shopper") <= MAX_SOCKET_PATH,
            "{}",
            dir.display()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_is_not_a_private_folder() {
        let dir = std::env::temp_dir().join(format!("hutch-private-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let target = dir.join("elsewhere");
        std::fs::create_dir_all(&target).expect("target");
        let link = dir.join("profile");
        std::os::unix::fs::symlink(&target, &link).expect("link");
        let refused = private_dir(&link).expect_err("refused");
        assert!(refused.contains("plain directory"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
