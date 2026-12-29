//! Signed skill sources. A source is `signed` when the fetched commit carries
//! an SSH signature (git's `gpg.format=ssh`) from a key the person trusts,
//! listed in `<app-data>/skills/allowed_signers` in ssh-keygen's
//! allowed-signers format. git and ssh-keygen do the checking; Hutch only
//! keeps public keys. Anything else, including a machine without
//! ssh-keygen, is `unverified`, which is how every source was treated before.

use std::path::{Path, PathBuf};

use crate::json::Json;

use super::source::Fetched;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signer {
    pub principal: String,
    pub public_key: String,
}

pub fn path(app_data: &Path) -> PathBuf {
    app_data.join("skills").join("allowed_signers")
}

fn valid_principal(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'@'))
}

/// `ssh-ed25519 AAAA…` with an optional comment, which is dropped.
fn normalize_key(key: &str) -> Result<String, String> {
    let mut words = key.split_whitespace();
    let (Some(kind), Some(body)) = (words.next(), words.next()) else {
        return Err("public_key must look like \"ssh-ed25519 AAAA...\"".to_string());
    };
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    if kind != "ssh-ed25519" || !body.starts_with("AAAA") || !body.bytes().all(base64) {
        return Err("public_key must be an ssh-ed25519 public key".to_string());
    }
    Ok(format!("{kind} {body}"))
}

pub fn load(app_data: &Path) -> Vec<Signer> {
    let text = std::fs::read_to_string(path(app_data)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let principal = words.next()?.to_string();
            let _namespaces = words.next()?;
            let public_key = words.collect::<Vec<_>>().join(" ");
            Some(Signer {
                principal,
                public_key,
            })
        })
        .collect()
}

fn save(app_data: &Path, signers: &[Signer]) -> Result<(), String> {
    let text: String = signers
        .iter()
        .map(|s| format!("{} namespaces=\"git\" {}\n", s.principal, s.public_key))
        .collect();
    let target = path(app_data);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::supervisor::paths::write_atomic(&target, &text).map_err(|e| e.to_string())
}

pub fn add(app_data: &Path, principal: &str, public_key: &str) -> Result<Vec<Signer>, String> {
    if !valid_principal(principal) {
        return Err("principal must be 1 to 64 letters, digits, '.', '_', '-' or '@'".to_string());
    }
    let public_key = normalize_key(public_key)?;
    let mut signers = load(app_data);
    signers.retain(|s| s.principal != principal);
    signers.push(Signer {
        principal: principal.to_string(),
        public_key,
    });
    save(app_data, &signers)?;
    Ok(signers)
}

pub fn remove(app_data: &Path, principal: &str) -> Result<Vec<Signer>, String> {
    let mut signers = load(app_data);
    signers.retain(|s| s.principal != principal);
    save(app_data, &signers)?;
    Ok(signers)
}

pub fn to_json(signers: &[Signer]) -> Json {
    Json::array(
        signers
            .iter()
            .map(|s| {
                Json::object(vec![
                    ("principal", Json::string(&s.principal)),
                    ("public_key", Json::string(&s.public_key)),
                ])
            })
            .collect(),
    )
}

/// The trusted principal that signed the fetched commit, if any.
pub fn verify(app_data: &Path, fetched: &Fetched) -> Option<String> {
    let allowed = path(app_data);
    if load(app_data).is_empty() {
        return None;
    }
    let stderr = fetched.verify_commit(&allowed)?;
    let after = stderr.split(" signature for ").nth(1)?;
    let principal = after.split(" with ").next()?.trim().to_string();
    valid_principal(&principal).then_some(principal)
}

/// Marks a review or catalog view `signed` by `principal`, or leaves it
/// `unverified`.
pub fn mark(view: &mut Json, signer: Option<&str>) {
    let Some(signer) = signer else {
        return;
    };
    if let Some(trust) = view.get_mut("trust") {
        *trust = Json::string("signed");
    }
    if let Json::Object(entries) = view {
        entries.push(("signed_by".to_string(), Json::string(signer)));
    }
}

#[cfg(test)]
mod tests;
