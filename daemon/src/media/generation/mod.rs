//! Asynchronous media generation jobs: provider adapters, safe artifact
//! validation, durable job store, cancellation and recovery.

pub mod adapters;
pub mod artifacts;
pub mod context;
pub mod error;
mod finalize;
pub mod manager;
mod manager_helpers;
pub mod provider_ops;
pub mod store;
pub mod types;
pub mod worker;

pub use manager::GenerationManager;

#[cfg(test)]
mod tests;
