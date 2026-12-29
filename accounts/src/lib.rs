//! Hutch web accounts, subscription entitlement and encrypted sync storage
//! (S4.2). The service never stores card data: checkout is Stripe-hosted in
//! test mode and entitlement transitions come only from signed webhooks.

pub mod auth;
pub mod client;
pub mod entitlement;
pub mod error;
pub mod handlers;
pub mod handlers_accounts;
pub mod html;
pub mod http;
pub mod plans;
pub mod server;
pub mod store;
pub mod stripe;
pub mod webhooks;

mod auth_pages;
mod auth_routes;
mod auth_web;

pub use server::{AccountService, serve};

/// Unix time used when no per-service clock file is configured.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
