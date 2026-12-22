//! The Hutch push-only relay forwarder (S4.1).
//!
//! Stateless by construction: routing claims live encrypted in the endpoint
//! URL, payloads are opaque Web Push ciphertext encrypted to the device, and
//! the forwarder keeps no database, files or subscription records.

pub mod client;
pub mod config;
mod config_resolve;
pub mod http;
pub mod jwt;
pub mod metrics;
pub mod provider;
pub mod ratelimit;
pub mod seal;
pub mod server;

pub use config::Config;
pub use http::{Request, Response, ServerHandle, serve};
pub use server::RelayState;
