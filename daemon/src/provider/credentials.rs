use std::io::Write;
use std::process::{Command, Stdio};

pub trait CredentialStore: Send + Sync {
    fn resolve(&self, reference: &str) -> Result<String, String>;
    fn store(&self, reference: &str, secret: &str) -> Result<(), String>;
    fn remove(&self, reference: &str) -> Result<bool, String> {
        let _ = reference;
        Err("this credential store cannot remove credentials".to_string())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCredentials;

impl CredentialStore for SystemCredentials {
    fn resolve(&self, reference: &str) -> Result<String, String> {
        if let Some(name) = reference.strip_prefix("env:") {
            let value = std::env::var(name)
                .map_err(|_| format!("credential {reference} is not set in the environment"))?;
            if value.is_empty() {
                return Err(format!("credential {reference} is empty"));
            }
            return Ok(value);
        }
        let (service, provider, bot) = parse_keychain_ref(reference)?;
        let mut command = Command::new("secret-tool");
        command.args(["lookup", "service", &service, "provider", &provider]);
        if let Some(bot) = &bot {
            command.args(["bot", bot]);
        }
        let output = command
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

    fn store(&self, reference: &str, secret: &str) -> Result<(), String> {
        if reference.starts_with("env:") {
            return Err(format!(
                "cannot write {reference}; environment credentials are supplied by the process"
            ));
        }
        if secret.is_empty() {
            return Err("refusing to store an empty credential".to_string());
        }
        let (service, provider, bot) = parse_keychain_ref(reference)?;
        let label = match &bot {
            Some(bot) => format!("Hutch {provider} {bot} provisioning key"),
            None => format!("Hutch {provider} credential"),
        };
        let mut command = Command::new("secret-tool");
        command.args([
            "store", "--label", &label, "service", &service, "provider", &provider,
        ]);
        if let Some(bot) = &bot {
            command.args(["bot", bot]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("secret-tool store failed for {reference}: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(secret.as_bytes())
                .and_then(|_| stdin.write_all(b"\n"))
                .map_err(|error| format!("cannot write credential {reference}: {error}"))?;
        }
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

    fn remove(&self, reference: &str) -> Result<bool, String> {
        if reference.starts_with("env:") {
            return Err(format!(
                "cannot remove {reference}; environment credentials are supplied by the process"
            ));
        }
        let (service, provider, bot) = parse_keychain_ref(reference)?;
        let mut command = Command::new("secret-tool");
        command.args(["clear", "service", &service, "provider", &provider]);
        if let Some(bot) = &bot {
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
}

pub fn keychain_present(reference: &str) -> bool {
    if let Some(name) = reference.strip_prefix("env:") {
        return std::env::var(name).is_ok_and(|value| !value.is_empty());
    }
    let Ok((service, provider, bot)) = parse_keychain_ref(reference) else {
        return false;
    };
    let mut command = Command::new("secret-tool");
    command.args(["lookup", "service", &service, "provider", &provider]);
    if let Some(bot) = &bot {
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

fn parse_keychain_ref(reference: &str) -> Result<(String, String, Option<String>), String> {
    let rest = reference
        .strip_prefix("keychain:")
        .ok_or_else(|| format!("credential {reference} is not a keychain or env reference"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(format!(
            "credential {reference} must be keychain:<service>/<provider>[/<bot>]"
        ));
    }
    Ok((
        parts[0].to_string(),
        parts[1].to_string(),
        parts.get(2).map(|value| value.to_string()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keychain_references_carry_no_secret_and_parse_cleanly() {
        assert_eq!(
            parse_keychain_ref("keychain:hutch/openrouter/default").expect("ref"),
            (
                "hutch".to_string(),
                "openrouter".to_string(),
                Some("default".to_string())
            )
        );
        assert!(parse_keychain_ref("env:TOKEN").is_err());
        assert!(parse_keychain_ref("keychain:only-service").is_err());
    }

    #[test]
    fn keychain_present_reads_env_without_touching_the_keychain() {
        assert!(keychain_present("env:HOME"));
        assert!(!keychain_present("env:HUTCH_MISSING_SETUP_CREDENTIAL"));
    }
}
