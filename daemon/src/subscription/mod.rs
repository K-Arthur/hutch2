//! Signing in to a ChatGPT plan with "Sign in with ChatGPT" (OpenAI's
//! documented OAuth flow for apps), so Hutch can run on the person's plan
//! usage; OpenCode Go and Command Code plans connected with the plan key
//! their docs give other clients. A Claude subscription is a prohibited
//! route: Anthropic does not let third-party apps sign in to Claude.ai
//! accounts, so it stays unavailable with that reason.

pub mod account;
pub mod callback;
pub mod catalog;
pub mod config;
pub mod encoding;
pub mod flow;
pub mod jwt;
pub mod oauth;
pub mod plan_key;
pub mod responses;
mod rsa;
pub mod signin;
pub mod store;
