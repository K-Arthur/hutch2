//! The OS keychain: the Secret Service through the `secret-tool` command on
//! Linux and other Unix systems, and Windows Credential Manager on Windows
//! (`keychain_windows.rs`). Both keep the same slot names, so a key stored on
//! one path is found by the same reference.

#[cfg(not(windows))]
use std::io::Write;
#[cfg(not(windows))]
use std::process::{Command, Stdio};

#[cfg(windows)]
pub(super) use super::keychain_windows::{clear, lookup, present, store};

pub(super) struct Slot<'a> {
    pub service: &'a str,
    pub provider: &'a str,
    pub bot: Option<&'a str>,
}

#[cfg(windows)]
impl Slot<'_> {
    /// Also the Credential Manager account name on Windows.
    pub(super) fn file_key(&self) -> String {
        match self.bot {
            Some(bot) => format!("{}/{}/{}", self.service, self.provider, bot),
            None => format!("{}/{}", self.service, self.provider),
        }
    }
}

#[cfg(not(windows))]
fn lookup_command(slot: &Slot<'_>) -> Command {
    let mut command = Command::new("secret-tool");
    command.args(["lookup", "service", slot.service, "provider", slot.provider]);
    if let Some(bot) = slot.bot {
        command.args(["bot", bot]);
    }
    command
}

#[cfg(not(windows))]
pub(super) fn lookup(slot: &Slot<'_>, reference: &str) -> Result<String, String> {
    let output = lookup_command(slot)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("secret-tool lookup failed for {reference}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "credential {reference} is not available in the OS keychain"
        ));
    }
    let secret = String::from_utf8(output.stdout)
        .map_err(|_| format!("credential {reference} is not valid UTF-8"))?;
    let secret = secret.trim_end_matches(['\r', '\n']).to_string();
    if secret.is_empty() {
        return Err(format!("credential {reference} is empty"));
    }
    Ok(secret)
}

#[cfg(not(windows))]
pub(super) fn store(slot: &Slot<'_>, reference: &str, secret: &str) -> Result<(), String> {
    let label = match slot.bot {
        Some(bot) => format!("Hutch {} {bot} provisioning key", slot.provider),
        None => format!("Hutch {} credential", slot.provider),
    };
    let mut command = Command::new("secret-tool");
    command.args([
        "store",
        "--label",
        &label,
        "service",
        slot.service,
        "provider",
        slot.provider,
    ]);
    if let Some(bot) = slot.bot {
        command.args(["bot", bot]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("secret-tool store failed for {reference}: {error}"))?;
    write_secret(&mut child, reference, secret)?;
    let status = child
        .wait()
        .map_err(|error| format!("cannot finish storing {reference}: {error}"))?;
    if !status.success() {
        return Err(format!(
            "credential {reference} could not be stored in the OS keychain"
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn write_secret(
    child: &mut std::process::Child,
    reference: &str,
    secret: &str,
) -> Result<(), String> {
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(secret.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .map_err(|error| format!("cannot write credential {reference}: {error}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn clear(slot: &Slot<'_>, reference: &str) -> Result<bool, String> {
    let mut command = Command::new("secret-tool");
    command.args(["clear", "service", slot.service, "provider", slot.provider]);
    if let Some(bot) = slot.bot {
        command.args(["bot", bot]);
    }
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("secret-tool clear failed for {reference}: {error}"))?;
    Ok(status.success())
}

#[cfg(not(windows))]
pub(super) fn present(slot: &Slot<'_>) -> bool {
    lookup_command(slot)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
