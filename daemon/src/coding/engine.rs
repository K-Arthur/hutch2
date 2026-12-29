//! Coding engine identities, binary discovery and launch descriptions.
//!
//! Engines are not LLM providers. Each descriptor names an operator-installed
//! binary, its default protocol and the narrow adapter used to prepare it.

use std::path::{Path, PathBuf};

use super::error::CodingError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineId {
    OpenCode,
    CommandCode,
}

impl EngineId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenCode => "opencode",
            Self::CommandCode => "command_code",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::OpenCode => "OpenCode",
            Self::CommandCode => "Command Code",
        }
    }

    pub fn parse(value: &str) -> Result<Self, CodingError> {
        match value {
            "opencode" | "OpenCode" => Ok(Self::OpenCode),
            "command_code" | "command-code" | "commandcode" | "Command Code" => {
                Ok(Self::CommandCode)
            }
            other => Err(CodingError::invalid(format!(
                "unknown coding engine {other}"
            ))),
        }
    }

    pub fn env_override(self) -> &'static str {
        match self {
            Self::OpenCode => "HUTCH_OPENCODE_BIN",
            Self::CommandCode => "HUTCH_COMMAND_CODE_BIN",
        }
    }

    pub fn default_binaries(self) -> &'static [&'static str] {
        match self {
            Self::OpenCode => &["opencode"],
            Self::CommandCode => &["command-code", "cmd"],
        }
    }

    pub fn all() -> [EngineId; 2] {
        [Self::OpenCode, Self::CommandCode]
    }

    pub fn launch_args(self) -> &'static [&'static str] {
        match self {
            Self::OpenCode => &["acp"],
            Self::CommandCode => &["acp"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuthMode {
    Proxy,
    External,
    PlanKey,
}

impl AuthMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proxy => "proxy",
            Self::External => "external",
            Self::PlanKey => "plan_key",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "proxy" | "hutch_router" => Some(Self::Proxy),
            "external" | "external_login" | "user_login" => Some(Self::External),
            "plan_key" | "isolated" => Some(Self::PlanKey),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelSource {
    HutchRouter,
    EngineNative,
}

impl ModelSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HutchRouter => "hutch_router",
            Self::EngineNative => "engine_native",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hutch_router" | "router" => Some(Self::HutchRouter),
            "engine_native" | "native" | "byok" => Some(Self::EngineNative),
            _ => None,
        }
    }
}

pub struct LaunchInput {
    pub app_data: PathBuf,
    pub process_key: String,
    pub binary: Option<PathBuf>,
    pub auth_mode: AuthMode,
    pub trusted: bool,
    pub zdr: bool,
    pub proxy_token: Option<String>,
    pub proxy_base: Option<String>,
    pub router_model: Option<String>,
    pub plan_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EngineLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub remove_env: Vec<String>,
    pub runtime_dir: PathBuf,
}

pub fn resolve_binary(engine: EngineId, configured: Option<&Path>) -> Result<PathBuf, CodingError> {
    if let Some(path) = configured {
        return Ok(path.to_path_buf());
    }
    if let Some(value) = std::env::var_os(engine.env_override()) {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() {
            return Ok(path);
        }
    }
    for name in engine.default_binaries() {
        if let Some(path) = find_on_path(name) {
            return Ok(path);
        }
    }
    Err(CodingError::unavailable(format!(
        "{} is not installed or not on PATH",
        engine.display_name()
    )))
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ""]
    } else {
        &[""]
    };
    for directory in std::env::split_paths(&path) {
        for extension in extensions {
            let candidate = directory.join(format!("{name}{extension}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Reads a short version banner from the binary. Returns `None` when the
/// binary cannot be run so status stays honest instead of assuming a version.
pub fn binary_version(path: &Path) -> Option<String> {
    let output = std::process::Command::new(path)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()?
            .trim()
            .to_string();
    }
    if text.is_empty() {
        None
    } else {
        Some(text.chars().take(120).collect())
    }
}

pub fn process_runtime_dir(app_data: &Path, engine: EngineId, process_key: &str) -> PathBuf {
    app_data
        .join("coding")
        .join("runtime")
        .join(engine.as_str())
        .join(process_key)
}
