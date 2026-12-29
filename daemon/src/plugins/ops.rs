//! Driving ZeroClaw's own plugin commands. ZeroClaw downloads, checks the
//! package digest, the manifest signature against the trusted keys, the
//! signed WASM digest, and load-checks the component in its sandbox; Hutch
//! adds the person's approval (a digest of what the catalog showed), runs the
//! command from a cleared environment with a time limit, and only against a
//! config that has Hutch's closed plugin settings with the current keys.
//!
//! Installed plugins stay off for the agent (`[plugins] enabled = false`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::skills::script_exec;

use super::catalog::{self, Entry};
use super::policy;

const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Engine {
    pub binary: PathBuf,
    pub config_dir: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

fn refused(status: u16, code: &'static str, message: impl Into<String>) -> Refused {
    Refused {
        status,
        code,
        message: message.into(),
    }
}

/// The approval digest for one catalog entry: what it is and what it needs.
pub fn digest(entry: &Entry) -> String {
    let (classes, _) = policy::needs(&entry.capabilities);
    let needs: Vec<&str> = classes.iter().map(|c| c.as_str()).collect();
    let text = format!(
        "{}\n{}\n{}\n{}\n{}",
        entry.name,
        entry.version,
        entry.sha256,
        entry.capabilities.join(","),
        needs.join(",")
    );
    sha256_hex(text.as_bytes())
}

fn run(
    engine: &Engine,
    args: &[&str],
    timeout: Duration,
) -> Result<(bool, String, String), Refused> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let cwd = engine.config_dir.to_string_lossy().to_string();
    let program = engine.binary.to_string_lossy().to_string();
    let env = [("ZEROCLAW_CONFIG_DIR", engine.config_dir.as_path())];
    let finished = script_exec::run(&program, &args, &cwd, &env, timeout)
        .map_err(|e| refused(502, "plugin_host_failed", e))?;
    if finished.timed_out {
        return Err(refused(
            504,
            "plugin_host_timeout",
            "the plugin host did not finish in time",
        ));
    }
    Ok((
        finished.code == Some(0),
        String::from_utf8_lossy(&finished.stdout).to_string(),
        String::from_utf8_lossy(&finished.stderr).to_string(),
    ))
}

/// ZeroClaw's own reason, first error line only, kept short.
fn host_error(stdout: &str, stderr: &str) -> String {
    let line = stderr
        .lines()
        .chain(stdout.lines())
        .find(|line| line.trim_start().starts_with("Error"))
        .unwrap_or("the plugin host refused the package");
    line.trim().chars().take(300).collect()
}

fn ensure_closed(engine: &Engine, app_data: &Path) -> Result<(), Refused> {
    let keys = super::trust::public_keys(app_data);
    if policy::config_is_closed(&engine.config_dir, &keys) {
        return Ok(());
    }
    Err(refused(
        409,
        "plugin_config_not_ready",
        "ZeroClaw's config does not have Hutch's plugin settings yet; start the engine once",
    ))
}

/// One line of `plugin list --verify`: `name vX.Y.Z — description [verdict]`.
pub fn parse_list(stdout: &str) -> Vec<Json> {
    let mut plugins = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        let mut words = line.split_whitespace();
        let (Some(name), Some(version)) = (words.next(), words.next()) else {
            continue;
        };
        let Some(version) = version.strip_prefix('v') else {
            continue;
        };
        if !line.contains(" — ") || !version.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let verdict = line
            .rfind('[')
            .filter(|_| line.ends_with(']'))
            .map(|start| line[start + 1..line.len() - 1].to_string())
            .unwrap_or_default();
        plugins.push(Json::object(vec![
            ("name", Json::string(name)),
            ("version", Json::string(version)),
            ("loads", Json::Bool(verdict == "loads")),
            ("verdict", Json::string(verdict)),
            ("enabled_for_agent", Json::Bool(false)),
        ]));
    }
    plugins
}

pub fn list(engine: &Engine, app_data: &Path) -> Result<Json, Refused> {
    ensure_closed(engine, app_data)?;
    let (ok, stdout, stderr) = run(engine, &["plugin", "list", "--verify"], LIST_TIMEOUT)?;
    if !ok {
        return Err(refused(
            502,
            "plugin_host_failed",
            host_error(&stdout, &stderr),
        ));
    }
    Ok(Json::array(parse_list(&stdout)))
}

fn installed(engine: &Engine, app_data: &Path, name: &str) -> Result<Option<Json>, Refused> {
    let view = list(engine, app_data)?;
    let found = view
        .as_array()
        .unwrap_or(&[])
        .iter()
        .find(|p| p.get("name").and_then(Json::as_str) == Some(name));
    Ok(found.cloned())
}

pub fn verify(engine: &Engine, app_data: &Path, name: &str) -> Result<Json, Refused> {
    valid_name(name)?;
    installed(engine, app_data, name)?.ok_or_else(|| {
        refused(
            404,
            "plugin_not_installed",
            format!("{name} is not installed"),
        )
    })
}

fn valid_name(name: &str) -> Result<(), Refused> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(refused(400, "bad_request", "not a plugin name"))
    }
}

pub struct InstallRequest<'a> {
    pub registry: &'a str,
    pub name: &'a str,
    pub version: &'a str,
    pub digest: &'a str,
}

/// Installs one registry entry after checking that it is still exactly what
/// the person approved. ZeroClaw refuses anything unsigned or untrusted.
pub fn install(
    engine: &Engine,
    app_data: &Path,
    request: &InstallRequest,
) -> Result<Json, Refused> {
    valid_name(request.name)?;
    ensure_closed(engine, app_data)?;
    let entry = catalog::find(request.registry, request.name, request.version)
        .map_err(|e| refused(502, "fetch_failed", e))?
        .ok_or_else(|| refused(404, "plugin_not_in_registry", "no such name and version"))?;
    let (_, unsupported) = policy::needs(&entry.capabilities);
    if !unsupported.is_empty() {
        let message = format!("unsupported capabilities: {}", unsupported.join(", "));
        return Err(refused(422, "unsupported_capability", message));
    }
    if digest(&entry) != request.digest {
        return Err(refused(
            409,
            "digest_mismatch",
            "the entry changed since it was reviewed",
        ));
    }
    let spec = format!("{}@{}", entry.name, entry.version);
    let args = [
        "plugin",
        "install",
        spec.as_str(),
        "--registry",
        request.registry,
    ];
    let (ok, stdout, stderr) = run(engine, &args, INSTALL_TIMEOUT)?;
    if !ok {
        return Err(refused(422, "plugin_refused", host_error(&stdout, &stderr)));
    }
    installed(engine, app_data, &entry.name)?
        .ok_or_else(|| refused(502, "plugin_host_failed", "installed but not listed"))
}

pub fn remove(engine: &Engine, app_data: &Path, name: &str) -> Result<Json, Refused> {
    valid_name(name)?;
    ensure_closed(engine, app_data)?;
    if installed(engine, app_data, name)?.is_none() {
        return Err(refused(
            404,
            "plugin_not_installed",
            format!("{name} is not installed"),
        ));
    }
    let (ok, stdout, stderr) = run(engine, &["plugin", "remove", name], LIST_TIMEOUT)?;
    if !ok {
        return Err(refused(
            502,
            "plugin_host_failed",
            host_error(&stdout, &stderr),
        ));
    }
    Ok(Json::object(vec![("removed", Json::string(name))]))
}

/// Writes the current trusted keys into an existing closed section of
/// ZeroClaw's config, so the next plugin command checks with them. A config
/// without the section is left for the engine's next start to write.
pub fn sync_config(config_dir: &Path, trusted_keys: &[String]) -> Result<bool, String> {
    let path = config_dir.join("config.toml");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    let head = policy::zeroclaw_section(&[]);
    let head = &head[..head.len() - "]\n".len()];
    let Some(start) = text.find(head) else {
        return Ok(false);
    };
    let Some(close) = text[start + head.len()..].find("]\n") else {
        return Ok(false);
    };
    let end = start + head.len() + close + "]\n".len();
    let updated = format!(
        "{}{}{}",
        &text[..start],
        policy::zeroclaw_section(trusted_keys),
        &text[end..]
    );
    crate::supervisor::paths::write_atomic(&path, &updated).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests;
