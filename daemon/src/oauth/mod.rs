//! OAuth pieces shared by every sign-in Hutch runs: the loopback redirect
//! receiver, PKCE and the RFC 8414 / RFC 9728 metadata rules. Each caller
//! (Studio publishing accounts, MCP connectors) keeps its own flow and
//! storage; only the security-sensitive parts live here.

pub mod listener;
pub mod metadata;
pub mod pkce;
