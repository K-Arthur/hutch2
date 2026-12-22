//! The process-backed secret store: environment variables and the OS keychain
//! through `secret-tool`. Only validated `SecretRequest` values reach this
//! module; the reference has already passed the operation allowlist.

use std::io::Write;
use std::process::{Command, Stdio};

use super::allowlist::{SecretAction, SecretReply, SecretRequest};
use super::allowlist::{SecretSlot::Env, SecretSlot::Keychain};

pub(super) fn execute(request: &SecretRequest) -> Result<SecretReply, String> {
    match request.slot() {
        Env { name } => execute_env(request.action(), name, request.reference()),
        Keychain {
            service,
            provider,
            bot,
        } => execute_keychain(
            request.action(),
            service,
            provider,
            bot.as_deref(),
            request.reference(),
            request.secret(),
        ),
    }
}

fn execute_env(action: SecretAction, name: &str, reference: &str) -> Result<SecretReply, String> {
    match action {
        SecretAction::Resolve => {
            let value = std::env::var(name)
                .map_err(|_| format!("credential {reference} is not set in the environment"))?;
            if value.is_empty() {
                return Err(format!("credential {reference} is empty"));
            }
            Ok(SecretReply::Value(value))
        }
        SecretAction::Store => Err(format!(
            "cannot write {reference}; environment credentials are supplied by the process"
        )),
        SecretAction::Remove => Err(format!(
            "cannot remove {reference}; environment credentials are supplied by the process"
        )),
        SecretAction::Present => Ok(SecretReply::Present(
            std::env::var(name).is_ok_and(|value| !value.is_empty()),
        )),
    }
}

fn execute_keychain(
    action: SecretAction,
    service: &str,
    provider: &str,
    bot: Option<&str>,
    reference: &str,
    secret: Option<&str>,
) -> Result<SecretReply, String> {
    match action {
        SecretAction::Resolve => {
            keychain_lookup(service, provider, bot, reference).map(SecretReply::Value)
        }
        SecretAction::Store => {
            let secret = secret
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "refusing to store an empty credential".to_string())?;
            keychain_store(service, provider, bot, reference, secret).map(|_| SecretReply::Stored)
        }
        SecretAction::Remove => {
            keychain_clear(service, provider, bot, reference).map(SecretReply::Removed)
        }
        SecretAction::Present => Ok(SecretReply::Present(keychain_present(
            service, provider, bot,
        ))),
    }
}

fn lookup_command(service: &str, provider: &str, bot: Option<&str>) -> Command {
    let mut command = Command::new("secret-tool");
    command.args(["lookup", "service", service, "provider", provider]);
    if let Some(bot) = bot {
        command.args(["bot", bot]);
    }
    command
}

fn keychain_lookup(
    service: &str,
    provider: &str,
    bot: Option<&str>,
    reference: &str,
) -> Result<String, String> {
    let output = lookup_command(service, provider, bot)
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

fn keychain_store(
    service: &str,
    provider: &str,
    bot: Option<&str>,
    reference: &str,
    secret: &str,
) -> Result<(), String> {
    let label = match bot {
        Some(bot) => format!("Hutch {provider} {bot} provisioning key"),
        None => format!("Hutch {provider} credential"),
    };
    let mut command = Command::new("secret-tool");
    command.args([
        "store", "--label", &label, "service", service, "provider", provider,
    ]);
    if let Some(bot) = bot {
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

fn keychain_clear(
    service: &str,
    provider: &str,
    bot: Option<&str>,
    reference: &str,
) -> Result<bool, String> {
    let mut command = Command::new("secret-tool");
    command.args(["clear", "service", service, "provider", provider]);
    if let Some(bot) = bot {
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

fn keychain_present(service: &str, provider: &str, bot: Option<&str>) -> bool {
    lookup_command(service, provider, bot)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
