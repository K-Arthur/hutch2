use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum PathError {
    NoHome,
    Io(io::Error),
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHome => formatter.write_str("cannot determine an app-data directory"),
            Self::Io(error) => write!(formatter, "app-data directory error: {error}"),
        }
    }
}

impl std::error::Error for PathError {}

impl From<io::Error> for PathError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn app_data_dir() -> Result<PathBuf, PathError> {
    if let Some(path) = std::env::var_os("HUTCH_APP_DATA") {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            return Ok(path);
        }
    }
    platform_app_data_dir().ok_or(PathError::NoHome)
}

fn platform_app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")?;
        return Some(PathBuf::from(base).join("hutch"));
    }
    #[cfg(target_os = "macos")]
    {
        let base = std::env::var_os("HOME")?;
        return Some(PathBuf::from(base).join("Library/Application Support/hutch"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
            let base = PathBuf::from(base);
            if base.is_absolute() {
                return Some(base.join("hutch"));
            }
        }
        let base = std::env::var_os("HOME")?;
        return Some(PathBuf::from(base).join(".local/share/hutch"));
    }
    #[allow(unreachable_code)]
    None
}

pub fn logs_dir(app_data: &Path) -> PathBuf {
    app_data.join("logs")
}

pub fn log_path(app_data: &Path) -> PathBuf {
    logs_dir(app_data).join("zeroclaw.log")
}

pub fn state_dir(app_data: &Path) -> PathBuf {
    app_data.join("state")
}

pub fn state_path(app_data: &Path) -> PathBuf {
    state_dir(app_data).join("supervisor.json")
}

pub fn installed_path(app_data: &Path) -> PathBuf {
    app_data.join("installed.json")
}

pub fn binaries_dir(app_data: &Path) -> PathBuf {
    app_data.join("bin")
}

pub fn config_dir(app_data: &Path) -> PathBuf {
    app_data.join("zeroclaw")
}

pub fn transcript_dir(app_data: &Path) -> PathBuf {
    app_data.join("transcript")
}

pub fn transcript_path(app_data: &Path) -> PathBuf {
    transcript_dir(app_data).join("events.jsonl")
}

pub fn ensure_dirs(app_data: &Path) -> io::Result<()> {
    fs::create_dir_all(binaries_dir(app_data))?;
    fs::create_dir_all(logs_dir(app_data))?;
    fs::create_dir_all(state_dir(app_data))?;
    fs::create_dir_all(config_dir(app_data))?;
    fs::create_dir_all(transcript_dir(app_data))?;
    Ok(())
}

pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    {
        use std::io::Write as _;
        let mut file = fs::File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
    }
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&temporary, path)
}
