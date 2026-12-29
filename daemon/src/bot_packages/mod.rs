//! Bot packages: signed files that share agent templates and an entry
//! conversation preset between Hutch users.
//!
//! Exporting signs a package with the user's Ed25519 publisher key. Reviewing
//! verifies the signature, parses the file strictly and lays out, in plain
//! words, everything installing it would allow. Installing takes the digest
//! the person reviewed and creates nothing unless the file still matches it.
//! A package never carries memory, credentials, workspace paths, transcripts
//! or standing rules, and installing never changes policy: each new agent gets
//! only the tools the review showed, under the person's own rules.
//!
//! There is no hosted catalog: sharing means passing the exported file on.

mod agents;
pub mod canonical;
mod export;
pub mod format;
mod install;
mod links;
mod registry;
mod review;
pub mod signing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_extra;
mod update;

pub use export::{EntrySpec, ExportRequest, export};
pub use format::{MAX_PACKAGE_BYTES, Package, parse};
pub use install::{Outcome, install, remove};
pub use registry::{Installed, list, to_json as registry_json};
pub use review::review;
pub use update::apply_update;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl PackageError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self::new(500, "internal_error", message)
    }
}

/// Parses a package and checks its signature against the key it names.
pub fn verified(value: &crate::json::Json) -> Result<Package, PackageError> {
    let package = parse(value)?;
    signing::verify(value, &package.manifest.publisher_key)
        .map_err(|message| PackageError::new(422, "invalid_signature", message))?;
    Ok(package)
}

/// The version waiting to be accepted for an installed package, if any.
pub fn pending_version(
    app_data: &std::path::Path,
    package_id: &str,
) -> Result<Option<String>, PackageError> {
    Ok(registry::pending(app_data, package_id)?.and_then(|value| {
        value
            .get("manifest")?
            .get("version")?
            .as_str()
            .map(str::to_string)
    }))
}

/// The id an installed template gets: `<package id>-<template id>`.
pub fn agent_id(package_id: &str, template_id: &str) -> String {
    format!("{package_id}-{template_id}")
}
