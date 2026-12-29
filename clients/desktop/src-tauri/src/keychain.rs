use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::keychain_file;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Scope the permissioned secret-file fallback to the app-data the shell uses.
pub fn configure(app_data: &Path) {
    let _ = ROOT.set(app_data.to_path_buf());
}

fn root() -> PathBuf {
    ROOT.get()
        .cloned()
        .unwrap_or_else(crate::paths::app_data_dir)
}

fn force_file() -> bool {
    std::env::var("HUTCH_CREDENTIAL_STORE")
        .is_ok_and(|value| value.trim().eq_ignore_ascii_case("file"))
}

pub fn service() -> String {
    std::env::var("HUTCH_KEYCHAIN_SERVICE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "hutch".to_string())
}

pub fn reference(provider: &str) -> String {
    format!("keychain:{}/{}", service(), provider)
}

pub fn exists(reference: &str) -> bool {
    let parsed = match parse(reference) {
        Ok(parsed) => parsed,
        Err(_) => return false,
    };
    if !force_file() && cfg!(target_os = "linux") && secret_tool_exists(&parsed) {
        return true;
    }
    #[cfg(windows)]
    if !force_file() && crate::keychain_windows::exists(&parsed.slot()) {
        return true;
    }
    keychain_file::exists(&root(), &parsed.slot()).unwrap_or(false)
}

pub fn remove(reference: &str) -> Result<bool, String> {
    let parsed = parse(reference)?;
    let mut removed = false;
    let mut errors = Vec::new();
    if !force_file() && cfg!(target_os = "linux") {
        match secret_tool_clear(&parsed) {
            Ok(result) => removed |= result,
            Err(error) => errors.push(error),
        }
    }
    #[cfg(windows)]
    if !force_file() {
        match crate::keychain_windows::remove(&parsed.slot()) {
            Ok(result) => removed |= result,
            Err(error) => errors.push(error),
        }
    }
    match keychain_file::remove(&root(), &parsed.slot()) {
        Ok(result) => removed |= result,
        Err(error) => errors.push(error),
    }
    if errors.is_empty() {
        Ok(removed)
    } else {
        Err(errors.join("; "))
    }
}

pub fn store_secret(reference: &str, label: &str, secret: &str) -> Result<(), String> {
    let parsed = parse(reference)?;
    let secret = secret.trim();
    if secret.is_empty() {
        return Err("The credential must not be empty.".to_string());
    }
    if force_file() {
        return keychain_file::store(&root(), &parsed.slot(), secret);
    }
    if cfg!(target_os = "linux") {
        match secret_tool_store(&parsed, label, secret) {
            Ok(()) => {
                if let Err(error) = keychain_file::remove(&root(), &parsed.slot()) {
                    crate::frame::log(&format!(
                        "keychain_file stale_secret_cleanup_error={}",
                        error.replace('\n', " ")
                    ));
                }
                return Ok(());
            }
            Err(keychain_error) => {
                return keychain_file::store(&root(), &parsed.slot(), secret)
                    .map_err(|file_error| format!("{keychain_error}; {file_error}"));
            }
        }
    }
    #[cfg(windows)]
    return match crate::keychain_windows::store(&parsed.slot(), secret) {
        Ok(()) => {
            if let Err(error) = keychain_file::remove(&root(), &parsed.slot()) {
                crate::frame::log(&format!(
                    "keychain_file stale_secret_cleanup_error={}",
                    error.replace('\n', " ")
                ));
            }
            Ok(())
        }
        Err(keychain_error) => keychain_file::store(&root(), &parsed.slot(), secret)
            .map_err(|file_error| format!("{keychain_error}; {file_error}")),
    };
    #[cfg(not(windows))]
    keychain_file::store(&root(), &parsed.slot(), secret)
}

fn secret_tool_exists(parsed: &Reference) -> bool {
    lookup_command(parsed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn lookup_command(parsed: &Reference) -> Command {
    let mut command = Command::new("secret-tool");
    command.args([
        "lookup",
        "service",
        parsed.service.as_str(),
        "provider",
        parsed.provider.as_str(),
    ]);
    if let Some(bot) = parsed.bot.as_deref() {
        command.args(["bot", bot]);
    }
    command
}

fn secret_tool_clear(parsed: &Reference) -> Result<bool, String> {
    let mut command = Command::new("secret-tool");
    command.args([
        "clear",
        "service",
        parsed.service.as_str(),
        "provider",
        parsed.provider.as_str(),
    ]);
    if let Some(bot) = parsed.bot.as_deref() {
        command.args(["bot", bot]);
    }
    let output = command
        .output()
        .map_err(|error| format!("secret-tool clear failed: {error}"))?;
    if output.status.success() {
        return Ok(true);
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if detail.is_empty() {
        "the OS keychain could not remove the credential".to_string()
    } else {
        format!("the OS keychain could not remove the credential: {detail}")
    })
}

fn secret_tool_store(parsed: &Reference, label: &str, secret: &str) -> Result<(), String> {
    let mut command = Command::new("secret-tool");
    command.args([
        "store",
        &format!("--label={label}"),
        "service",
        parsed.service.as_str(),
        "provider",
        parsed.provider.as_str(),
    ]);
    if let Some(bot) = parsed.bot.as_deref() {
        command.args(["bot", bot]);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("secret-tool store failed: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin
            .write_all(secret.as_bytes())
            .map_err(|error| format!("secret-tool input failed: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("secret-tool wait failed: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if detail.is_empty() {
        "the OS keychain could not store the credential".to_string()
    } else {
        format!("the OS keychain could not store the credential: {detail}")
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    service: String,
    provider: String,
    bot: Option<String>,
}

impl Reference {
    fn slot(&self) -> String {
        match self.bot.as_deref() {
            Some(bot) => format!("{}/{}/{}", self.service, self.provider, bot),
            None => format!("{}/{}", self.service, self.provider),
        }
    }
}

fn parse(reference: &str) -> Result<Reference, String> {
    let rest = reference
        .strip_prefix("keychain:")
        .ok_or_else(|| format!("credential {reference} is not a keychain reference"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(format!(
            "credential {reference} must be keychain:<service>/<provider>[/<bot>]"
        ));
    }
    Ok(Reference {
        service: parts[0].to_string(),
        provider: parts[1].to_string(),
        bot: parts.get(2).map(|value| value.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_router_reference_shape() {
        assert_eq!(
            parse("keychain:hutch/openrouter").expect("reference"),
            Reference {
                service: "hutch".to_string(),
                provider: "openrouter".to_string(),
                bot: None,
            }
        );
        assert_eq!(
            parse("keychain:hutch/openrouter/default")
                .expect("provisioning reference")
                .bot,
            Some("default".to_string())
        );
        assert!(parse("env:KEY").is_err());
        assert!(parse("keychain:only-service").is_err());
    }

    #[test]
    fn reference_uses_the_default_service() {
        if std::env::var("HUTCH_KEYCHAIN_SERVICE").is_err() {
            assert_eq!(reference("openrouter"), "keychain:hutch/openrouter");
        }
    }
}
