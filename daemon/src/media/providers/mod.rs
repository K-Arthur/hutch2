//! Media, speech and music provider registry: static capability catalog,
//! independent role selection and live-verification records.
//!
//! Execution adapters live under `crate::media::generation`; this module only
//! describes what a provider can do and whether it is connected.

pub mod capabilities;
pub mod catalog;
pub mod model;
pub mod selection;
pub mod view;

pub use capabilities::MediaCapability;
pub use catalog::{find, resolve_alias};
pub use model::{EndpointPolicyKind, MediaProvider, ModelSource, VerificationMethod};
pub use view::MediaQuery;

#[cfg(test)]
mod tests;
