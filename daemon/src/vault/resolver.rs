//! Runtime secret resolution for Vault, environment and file references.
//!
//! Values are returned in a redacted wrapper that never implements Display or
//! serialization, and the plaintext is dropped (wiped) when the wrapper is
//! dropped. Resolution is authorized per principal; bot and agent principals
//! must present a live capability naming the exact reference. There is no
//! plaintext cache: every Vault resolution reads the current store and checks
//! the current revision and key, so updates, revokes and rotation take effect
//! immediately. Environment and file references are not handed to bots or
//! agents. Keychain references resolve through the existing credential
//! allowlist, and external providers fail closed because none is configured.

use std::fmt;
use std::path::Path;

use super::Vault;
use super::access::Principal;
use super::error::VaultError;
use super::secret_ref::SecretRef;

const MAX_FILE_SECRET: u64 = 64 * 1024;

/// A resolved secret value. Debug is redacted; there is no Display, Clone or
/// serialization; bytes are wiped on drop.
pub struct ResolvedSecret {
    bytes: Vec<u8>,
    reference: String,
    source: SecretSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretSource {
    Vault,
    Environment,
    File,
}

impl ResolvedSecret {
    fn new(bytes: Vec<u8>, reference: String, source: SecretSource) -> Self {
        Self {
            bytes,
            reference,
            source,
        }
    }

    pub fn reference(&self) -> &str {
        &self.reference
    }

    pub fn source(&self) -> SecretSource {
        self.source
    }

    /// Run a closure over the plaintext while ownership stays inside the
    /// wrapper. Callers must not copy the value into logs, prompts, tool
    /// results or storage.
    pub fn expose<T>(&self, use_value: impl FnOnce(&str) -> T) -> Result<T, VaultError> {
        let text = self.as_str()?;
        Ok(use_value(text))
    }

    pub fn as_str(&self) -> Result<&str, VaultError> {
        std::str::from_utf8(&self.bytes)
            .map_err(|_| VaultError::Invalid("the resolved secret is not valid UTF-8".to_string()))
    }
}

impl fmt::Debug for ResolvedSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResolvedSecret")
            .field("reference", &self.reference)
            .field("source", &self.source)
            .field("value", &"<redacted>")
            .finish()
    }
}

impl Drop for ResolvedSecret {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}

/// Inputs to one resolution: the reference, the caller principal and, for bot
/// or agent principals, the capability handle minted by the Vault.
#[derive(Clone, Debug)]
pub struct ResolveRequest {
    pub reference: String,
    pub principal: Principal,
    pub capability_id: Option<String>,
    pub purpose: String,
}

impl ResolveRequest {
    pub fn new(
        reference: impl Into<String>,
        principal: Principal,
        purpose: impl Into<String>,
    ) -> Self {
        Self {
            reference: reference.into(),
            principal,
            capability_id: None,
            purpose: purpose.into(),
        }
    }

    pub fn with_capability(mut self, capability_id: impl Into<String>) -> Self {
        self.capability_id = Some(capability_id.into());
        self
    }
}

/// Focused runtime resolver: no plaintext cache, principal-scoped Vault
/// resolution plus guarded environment/file reads and outbound injection.
pub struct SecretResolver {
    vault: std::sync::Arc<Vault>,
}

impl SecretResolver {
    pub fn new(vault: std::sync::Arc<Vault>) -> Self {
        Self { vault }
    }

    pub fn vault(&self) -> &std::sync::Arc<Vault> {
        &self.vault
    }

    pub fn resolve(&self, request: &ResolveRequest) -> Result<ResolvedSecret, VaultError> {
        let reference = SecretRef::parse(&request.reference)?;
        match reference {
            SecretRef::Vault { .. } => {
                let canonical = reference.canonical();
                let value = self.vault.resolve_value(
                    &request.principal,
                    &canonical,
                    request.capability_id.as_deref(),
                    &request.purpose,
                )?;
                Ok(ResolvedSecret::new(
                    value.into_bytes(),
                    canonical,
                    SecretSource::Vault,
                ))
            }
            SecretRef::Env { ref name } => {
                require_non_agent_scope(&request.principal, "environment", &reference)?;
                let value = std::env::var(name).map_err(|_| {
                    VaultError::NotFound(format!(
                        "environment credential {} is not set",
                        reference.canonical()
                    ))
                })?;
                if value.is_empty() {
                    return Err(VaultError::NotFound(format!(
                        "environment credential {} is empty",
                        reference.canonical()
                    )));
                }
                Ok(ResolvedSecret::new(
                    value.into_bytes(),
                    reference.canonical(),
                    SecretSource::Environment,
                ))
            }
            SecretRef::File { ref path } => {
                require_non_agent_scope(&request.principal, "file", &reference)?;
                let bytes = read_file_secret(path, &reference)?;
                Ok(ResolvedSecret::new(
                    bytes,
                    reference.canonical(),
                    SecretSource::File,
                ))
            }
            SecretRef::Keychain { .. } => Err(VaultError::UnsupportedReference(
                "keychain references resolve through the credential allowlist operations, not the generic resolver".to_string(),
            )),
            SecretRef::External { provider, .. } => Err(VaultError::UnsupportedReference(format!(
                "external secret provider {provider} is not configured; refusing to fall back"
            ))),
        }
    }

    /// Egress-time injection: resolve the reference, place the credential in
    /// an outbound header and drop the temporary plaintext. The header value is
    /// still a live secret in the request; it must never be logged or returned
    /// to an agent.
    pub fn inject_header(
        &self,
        request: &ResolveRequest,
        headers: &mut Vec<(String, String)>,
        header: &str,
        prefix: &str,
    ) -> Result<(), VaultError> {
        let resolved = self.resolve(request)?;
        let value = resolved.as_str()?;
        headers.push((header.to_string(), format!("{prefix}{value}")));
        Ok(())
    }
}

fn require_non_agent_scope(
    principal: &Principal,
    source: &str,
    reference: &SecretRef,
) -> Result<(), VaultError> {
    match principal {
        Principal::User | Principal::Service(_) => Ok(()),
        Principal::Bot(_) | Principal::Agent { .. } => Err(VaultError::AccessDenied(format!(
            "{source} reference {} is not resolvable by an agent or bot run",
            reference.canonical()
        ))),
    }
}

fn read_file_secret(path: &Path, reference: &SecretRef) -> Result<Vec<u8>, VaultError> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        VaultError::NotFound(format!(
            "file credential {} cannot be read: {error}",
            reference.canonical()
        ))
    })?;
    if !metadata.is_file() {
        return Err(VaultError::Invalid(format!(
            "file credential {} is not a regular file",
            reference.canonical()
        )));
    }
    if metadata.len() > MAX_FILE_SECRET {
        return Err(VaultError::Invalid(format!(
            "file credential {} is too large",
            reference.canonical()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(VaultError::AccessDenied(format!(
                "file credential {} must not be accessible to group or others (use 0600)",
                reference.canonical()
            )));
        }
    }
    let bytes = std::fs::read(path).map_err(|error| {
        VaultError::NotFound(format!(
            "file credential {} cannot be read: {error}",
            reference.canonical()
        ))
    })?;
    let mut trimmed = bytes;
    while trimmed.ends_with(b"\n") || trimmed.ends_with(b"\r") {
        trimmed.pop();
    }
    if trimmed.is_empty() {
        return Err(VaultError::NotFound(format!(
            "file credential {} is empty",
            reference.canonical()
        )));
    }
    Ok(trimmed)
}
