//! Per-assistant allowed browser sites held in the capability grant. The list
//! narrows the global policy domain allowlist and can never widen it; only
//! the person edits it through the bearer-gated computer routes.

use super::config::{reject_unknown, required_string};
use crate::json::Json;

/// One site in an assistant's capability grant. A host must match a grant
/// here and a domain entry in `policy.json` to be reached by the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowedDomain {
    pub value: String,
    pub include_subdomains: bool,
    pub added_at: String,
}

impl AllowedDomain {
    pub fn covers(&self, host: &str) -> bool {
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        if self.include_subdomains {
            host == self.value || host.ends_with(&format!(".{}", self.value))
        } else {
            host == self.value
        }
    }
}

/// At most this many per-agent sites; enough for real work and bounded for
/// parsing and display.
pub const MAX_ALLOWED_DOMAINS: usize = 200;

/// Normalizes and validates one site host. Only a hostname or IP literal is
/// accepted: schemes, paths, ports, user names, wildcards and control
/// characters are refused so the stored value is exactly what the browser's
/// URL parser compares against.
pub fn normalize_domain(input: &str) -> Result<String, String> {
    if input.chars().any(char::is_control) {
        return Err("a site must not contain control characters".to_string());
    }
    let value = input.trim().to_ascii_lowercase();
    if value.is_empty() || value.len() > 253 {
        return Err("a site must be a host name of 1 to 253 characters".to_string());
    }
    if value.chars().any(char::is_whitespace) {
        return Err("a site must not contain whitespace".to_string());
    }
    if value.parse::<std::net::IpAddr>().is_ok() {
        return Ok(value);
    }
    if value.contains([':', '/', '\\', '@', '?', '#', '*', '[', ']', '%']) {
        return Err(
            "a site must be a host name, without a scheme, path, port or wildcard".to_string(),
        );
    }
    for label in value.split('.') {
        let valid = !label.is_empty()
            && label.len() <= 63
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            && !label.starts_with('-')
            && !label.ends_with('-');
        if !valid {
            return Err(format!("{input:?} is not a valid host name"));
        }
    }
    Ok(value)
}

pub fn allowed_domains_json(domains: &[AllowedDomain]) -> Json {
    Json::Array(
        domains
            .iter()
            .map(|domain| {
                Json::object(vec![
                    ("value", Json::string(&domain.value)),
                    ("include_subdomains", Json::from(domain.include_subdomains)),
                    ("added_at", Json::string(&domain.added_at)),
                ])
            })
            .collect(),
    )
}

fn parse_one_domain(item: &Json) -> Result<AllowedDomain, String> {
    let object = item
        .as_object()
        .ok_or_else(|| "bot config: allowed_domains items must be objects".to_string())?;
    reject_unknown(object, &["value", "include_subdomains", "added_at"])?;
    let raw = required_string(item, "value")?;
    let value = normalize_domain(&raw)?;
    let include_subdomains = match item.get("include_subdomains") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => {
            return Err(
                "bot config: allowed_domains include_subdomains must be a boolean".to_string(),
            );
        }
    };
    let added_at = match item.get("added_at") {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(text)) if text.len() <= 64 && !text.chars().any(char::is_control) => {
            text.clone()
        }
        Some(_) => {
            return Err(
                "bot config: allowed_domains added_at must be a timestamp string".to_string(),
            );
        }
    };
    Ok(AllowedDomain {
        value,
        include_subdomains,
        added_at,
    })
}

pub fn parse_allowed_domains(value: Option<&Json>) -> Result<Vec<AllowedDomain>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| "bot config: allowed_domains must be an array".to_string())?;
    if items.len() > MAX_ALLOWED_DOMAINS {
        return Err(format!(
            "bot config: allowed_domains may hold at most {MAX_ALLOWED_DOMAINS} sites"
        ));
    }
    items.iter().map(parse_one_domain).collect()
}

pub fn validate_allowed_domains(bot_id: &str, domains: &[AllowedDomain]) -> Result<(), String> {
    if domains.len() > MAX_ALLOWED_DOMAINS {
        return Err(format!(
            "bot {bot_id} lists more than {MAX_ALLOWED_DOMAINS} allowed sites"
        ));
    }
    for domain in domains {
        let normalized = normalize_domain(&domain.value)?;
        if normalized != domain.value {
            return Err(format!(
                "bot {bot_id} site {:?} must be stored normalized as {normalized:?}",
                domain.value
            ));
        }
        if domain.added_at.len() > 64 || domain.added_at.chars().any(char::is_control) {
            return Err(format!(
                "bot {bot_id} site {} has a malformed added_at",
                domain.value
            ));
        }
    }
    let mut sites: Vec<&str> = domains.iter().map(|domain| domain.value.as_str()).collect();
    sites.sort_unstable();
    sites.dedup();
    if sites.len() != domains.len() {
        return Err(format!("bot {bot_id} lists a site twice"));
    }
    Ok(())
}
