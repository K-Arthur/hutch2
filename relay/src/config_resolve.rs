//! Configuration validation and secret-reference resolution for the relay.

use std::net::SocketAddr;

use super::config::{ApnsConfig, Config, FcmConfig, ResolvedApns, ResolvedFcm, RuntimeConfig};
use super::seal::{SealKey, Sealer};

impl Config {
    /// Validate and resolve the configuration without touching the network.
    pub fn resolve(self) -> Result<RuntimeConfig, String> {
        let public_base_url = self.public_base_url.trim_end_matches('/').to_string();
        if public_base_url.is_empty() || !public_base_url.starts_with("http") {
            return Err("public_base_url must be an http(s) URL".to_string());
        }
        validate_listen(&self.listen)?;
        let keys = self
            .seal_keys
            .into_iter()
            .map(|entry| SealKey::parse(&entry.id, &entry.key))
            .collect::<Result<Vec<_>, _>>()?;
        if keys.is_empty() {
            return Err("at least one seal key is required".to_string());
        }
        let sealer = Sealer::new(keys, &self.active_seal_key)?;
        let fcm = match self.fcm {
            Some(config) => Some(resolve_fcm(config)?),
            None => None,
        };
        let apns = match self.apns {
            Some(config) => Some(resolve_apns(config)?),
            None => None,
        };
        if fcm.is_none() && apns.is_none() {
            return Err("at least one push provider must be configured".to_string());
        }
        if self.rate_limit_per_minute == 0 {
            return Err("rate_limit_per_minute must be positive".to_string());
        }
        Ok(RuntimeConfig {
            listen: self.listen,
            public_base_url,
            registration_token: self.registration_token.filter(|value| !value.is_empty()),
            sealer,
            fcm,
            apns,
            rate_limit_per_minute: self.rate_limit_per_minute,
        })
    }
}

fn validate_listen(listen: &str) -> Result<(), String> {
    if listen.parse::<SocketAddr>().is_err() {
        return Err("listen must be a socket address".to_string());
    }
    Ok(())
}

fn resolve_fcm(config: FcmConfig) -> Result<ResolvedFcm, String> {
    let service_account = resolve_secret(
        config.service_account,
        config.service_account_ref,
        "FCM service account",
    )?;
    validate_identifier(&config.project_id, "project_id")?;
    validate_label(&config.app, "app")?;
    validate_label(&config.environment, "environment")?;
    Ok(ResolvedFcm {
        project_id: config.project_id,
        app: config.app,
        environment: config.environment,
        service_account,
        token_uri: config
            .token_uri
            .unwrap_or_else(|| "https://oauth2.googleapis.com/token".to_string()),
        base_url: config
            .base_url
            .unwrap_or_else(|| "https://fcm.googleapis.com/v1/projects".to_string()),
    })
}

fn resolve_apns(config: ApnsConfig) -> Result<ResolvedApns, String> {
    let private_key = resolve_secret(
        config.private_key,
        config.private_key_ref,
        "APNs private key",
    )?;
    validate_label(&config.app, "app")?;
    validate_label(&config.environment, "environment")?;
    validate_identifier(&config.team_id, "team_id")?;
    validate_identifier(&config.key_id, "key_id")?;
    let default_base = if config.environment == "prod" {
        "https://api.push.apple.com"
    } else {
        "https://api.sandbox.push.apple.com"
    };
    Ok(ResolvedApns {
        app: config.app,
        environment: config.environment,
        team_id: config.team_id,
        key_id: config.key_id,
        private_key,
        base_url: config.base_url.unwrap_or_else(|| default_base.to_string()),
    })
}

fn resolve_secret(
    inline: Option<String>,
    reference: Option<String>,
    name: &str,
) -> Result<String, String> {
    if let Some(value) = inline.filter(|value| !value.is_empty()) {
        return Ok(value);
    }
    let reference = reference
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is required"))?;
    if let Some(variable) = reference.strip_prefix("env:") {
        let value = std::env::var(variable)
            .map_err(|_| format!("{name} environment variable is not set"))?;
        if value.is_empty() {
            return Err(format!("{name} environment variable is empty"));
        }
        return Ok(value);
    }
    if let Some(path) = reference.strip_prefix("file:") {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read the {name} file: {error}"))?;
        if text.trim().is_empty() {
            return Err(format!("the {name} file is empty"));
        }
        return Ok(text);
    }
    Err(format!("{name} reference must start with env: or file:"))
}

fn validate_identifier(value: &str, name: &str) -> Result<(), String> {
    let ok = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if !ok {
        return Err(format!("{name} contains unsupported characters"));
    }
    Ok(())
}

fn validate_label(value: &str, name: &str) -> Result<(), String> {
    let ok = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| (0x21..=0x7e).contains(&byte) && byte != b'/');
    if !ok {
        return Err(format!("{name} contains unsupported characters"));
    }
    Ok(())
}
