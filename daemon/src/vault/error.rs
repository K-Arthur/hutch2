//! Errors from the Vault domain. Messages never contain secret values or key
//! material and map to stable codes for channel problems.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultError {
    KeyUnavailable(String),
    Invalid(String),
    InvalidReference(String),
    UnsupportedReference(String),
    Unsupported(String),
    NotFound(String),
    Conflict(String),
    AccessDenied(String),
    Revoked(String),
    Expired(String),
    CorruptCiphertext(String),
    AuditTampered(String),
    Io(String),
    StoreBusy(String),
}

impl VaultError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::KeyUnavailable(_) => "vault_key_unavailable",
            Self::Invalid(_) => "vault_invalid_request",
            Self::InvalidReference(_) => "vault_invalid_reference",
            Self::UnsupportedReference(_) => "vault_unsupported_reference",
            Self::Unsupported(_) => "vault_unsupported",
            Self::NotFound(_) => "vault_not_found",
            Self::Conflict(_) => "vault_conflict",
            Self::AccessDenied(_) => "vault_access_denied",
            Self::Revoked(_) => "vault_secret_revoked",
            Self::Expired(_) => "vault_secret_expired",
            Self::CorruptCiphertext(_) => "vault_corrupt_ciphertext",
            Self::AuditTampered(_) => "vault_audit_tampered",
            Self::Io(_) => "vault_io_error",
            Self::StoreBusy(_) => "vault_store_busy",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::Invalid(_) | Self::InvalidReference(_) => 400,
            Self::UnsupportedReference(_) | Self::Unsupported(_) => 400,
            Self::AccessDenied(_) | Self::Revoked(_) | Self::Expired(_) => 403,
            Self::NotFound(_) => 404,
            Self::Conflict(_) => 409,
            Self::StoreBusy(_) | Self::KeyUnavailable(_) => 503,
            Self::CorruptCiphertext(_) | Self::AuditTampered(_) | Self::Io(_) => 500,
        }
    }
}

impl fmt::Display for VaultError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyUnavailable(message)
            | Self::Invalid(message)
            | Self::InvalidReference(message)
            | Self::UnsupportedReference(message)
            | Self::Unsupported(message)
            | Self::NotFound(message)
            | Self::Conflict(message)
            | Self::AccessDenied(message)
            | Self::Revoked(message)
            | Self::Expired(message)
            | Self::CorruptCiphertext(message)
            | Self::AuditTampered(message)
            | Self::Io(message)
            | Self::StoreBusy(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for VaultError {}
