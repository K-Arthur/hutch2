//! Hutch's daemon-owned email layer: accounts, OAuth/IMAP/SMTP connections,
//! reading, drafts, approval-gated sends, reversible mailbox actions and
//! local state events for the desktop and TUI approval surfaces.

pub mod account_status;
pub mod accounts;
pub mod actions;
pub mod apps;
pub mod credentials;
pub mod drafts;
pub mod encoding;
pub mod events;
pub mod mime;
pub mod oauth;
pub mod profile;
pub mod providers;
pub mod send;
pub mod service;
pub mod store;
pub mod tools;
pub mod types;
pub mod util;

pub use service::MailService;
