//! Secure sign-in for the accounts service: Argon2id passwords, server-side
//! session cookies with refresh rotation and replay detection, CSRF and origin
//! checks, email verification, password reset, reauthentication, throttling
//! and a persisted audit trail. Secrets and session tokens are stored hashed.

pub mod audit;
pub mod config;
pub mod cookies;
pub mod mail;
pub mod model;
pub mod ops;
pub mod ops_manage;
pub mod password;
pub mod session;
pub mod throttle;
pub mod tokens;

pub use config::AuthConfig;
