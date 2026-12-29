//! Secure sign-in for the accounts service: Argon2id passwords, server-side
//! session cookies with refresh rotation and replay detection, CSRF and origin
//! checks, email verification and email change, password reset, TOTP MFA with
//! single-use recovery codes, reauthentication, throttling and a persisted
//! audit trail. Secrets and session tokens are stored hashed.

pub mod audit;
pub mod config;
pub mod cookies;
pub mod encoding;
pub mod mail;
pub mod mfa;
pub mod model;
pub mod ops;
pub mod ops_account;
pub mod ops_manage;
pub mod ops_mfa;
pub mod ops_password;
pub mod ops_reauth;
pub mod ops_signup;
pub mod password;
pub mod session;
pub mod throttle;
pub mod tokens;
pub mod totp;

pub use config::AuthConfig;
