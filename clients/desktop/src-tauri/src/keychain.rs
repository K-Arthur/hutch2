use std::io::Write;
use std::process::{Command, Stdio};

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
    if !cfg!(target_os = "linux") {
        return false;
    }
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
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

pub fn store(reference: &str, secret: &str) -> Result<(), String> {
    if secret.trim().is_empty() {
        return Err("refusing to store an empty provider key".to_string());
    }
    let parsed = parse(reference)?;
    if !cfg!(target_os = "linux") {
        return Err(
            "S1.7 reads provider keys from the Linux Secret Service; the macOS and Windows credential managers are not wired yet."
                .to_string(),
        );
    }
    let label = match parsed.bot.as_deref() {
        Some(bot) => format!("Hutch {} {bot} provisioning key", parsed.provider),
        None => format!("Hutch {} credential", parsed.provider),
    };
    let mut command = Command::new("secret-tool");
    command.args([
        "store",
        "--label",
        label.as_str(),
        "service",
        parsed.service.as_str(),
        "provider",
        parsed.provider.as_str(),
    ]);
    if let Some(bot) = parsed.bot.as_deref() {
        command.args(["bot", bot]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("secret-tool store failed: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(secret.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .map_err(|error| format!("cannot pass the key to the OS keychain: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("cannot finish the OS keychain write: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if detail.is_empty() {
        "the OS keychain refused the key (is its Secret Service unlocked?)".to_string()
    } else {
        format!("the OS keychain refused the key: {detail}")
    })
}

pub fn remove(reference: &str) -> Result<bool, String> {
    let parsed = parse(reference)?;
    if !cfg!(target_os = "linux") {
        return Err(
            "S1.7 reads provider keys from the Linux Secret Service; the macOS and Windows credential managers are not wired yet."
                .to_string(),
        );
    }
    if !exists(reference) {
        return Ok(false);
    }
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
        format!("the OS keychain could not remove {reference}")
    } else {
        format!("the OS keychain could not remove {reference}: {detail}")
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    service: String,
    provider: String,
    bot: Option<String>,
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
