//! Canonical contract and config-schema versions for daemon-owned artifacts.
//!
//! The C1-C5 machine contracts under `contracts/` are the source of truth.
//! `scripts/check_versions.py` is wired into `scripts/check.sh` and fails when
//! these constants, the contract schemas, the contracts docs table, generated
//! desktop tokens, or current conformance evidence drift apart. When a contract
//! version moves, widen the legacy list (never drop old versions), update the
//! machine contract and conformance evidence, then update these constants. Any
//! legacy field transformation belongs in `provider/migrate.rs`.

/// C3 transcript record schema version written for every new record.
pub const C3_SCHEMA_VERSION: &str = "1.9.0";
/// Earlier C3 schema versions still accepted on read.
pub const C3_LEGACY_SCHEMA_VERSIONS: &[&str] = &[
    "1.0.0", "1.1.0", "1.2.0", "1.3.0", "1.4.0", "1.5.0", "1.6.0", "1.7.0", "1.8.0",
];
/// Session transcript export document schema identifier and version.
pub const EXPORT_SCHEMA: &str = "hutch.transcript.export";
pub const EXPORT_SCHEMA_VERSION: &str = "1.0.0";
/// C4 provider and router contract version written for new artifacts.
pub const C4_CONTRACT_VERSION: &str = "1.4.0";
/// Earlier C4 contract versions migrated to `C4_CONTRACT_VERSION` on load.
pub const C4_LEGACY_CONTRACT_VERSIONS: &[&str] = &["1.0.0", "1.1.0", "1.2.0", "1.3.0"];

/// Internal bot config schema version. 1.1.0 adds the agent's origin, 1.2.0
/// the agents it may delegate to and 1.3.0 its allowed browser sites.
pub const BOT_CONFIG_VERSION: &str = "1.3.0";
/// Earlier bot config versions still read; 1.0.0 loads with a user origin,
/// 1.0.0 and 1.1.0 load with no delegates and all load with no allowed sites.
pub const BOT_CONFIG_LEGACY_VERSIONS: &[&str] = &["1.0.0", "1.1.0", "1.2.0"];
/// The bot config version that first carried the `delegates` field.
pub const BOT_CONFIG_DELEGATES_VERSION: &str = "1.2.0";
/// Coding session index schema (`<app-data>/coding/sessions.json`).
pub const CODING_SESSION_INDEX_VERSION: &str = "1.0.0";
/// Coding workspace registry schema (`<app-data>/coding/workspaces.json`).
pub const CODING_WORKSPACE_INDEX_VERSION: &str = "1.0.0";
/// Version of the shipped ready-made agent templates; an agent made from
/// one records it as its origin version. Bump when a template's spec changes.
pub const READY_MADE_TEMPLATE_VERSION: &str = "1.0.0";
/// Signed bot package file format version (`hutch.bot-package`).
pub const BOT_PACKAGE_FORMAT_VERSION: &str = "1.0.0";
/// Internal watchers config schema version.
pub const WATCHER_CONFIG_VERSION: &str = "1.0.0";
/// Routine definition file schema version (`<app-data>/routines/*.json`).
pub const ROUTINE_CONFIG_VERSION: &str = "1.1.0";
/// Earlier routine definition versions still read.
pub const ROUTINE_CONFIG_LEGACY_VERSIONS: &[&str] = &["1.0.0"];
/// Webhook token digests file schema version (`<app-data>/hooks/tokens.json`).
pub const HOOK_TOKENS_VERSION: &str = "1.1.0";
/// Earlier hook token versions still read.
pub const HOOK_TOKENS_LEGACY_VERSIONS: &[&str] = &["1.0.0"];
/// Browser backend record schema version (`<app-data>/computer/backend.json`).
pub const COMPUTER_BACKEND_VERSION: &str = "1.0.0";
/// The agent-browser release browser use runs, pinned by SHA-256 in
/// `computer/backend.rs`.
pub const AGENT_BROWSER_VERSION: &str = "0.45.1";
/// Internal MCP server config schema version.
pub const MCP_CONFIG_VERSION: &str = "1.0.0";
/// Internal skills config schema version.
pub const SKILL_CONFIG_VERSION: &str = "1.0.0";
/// `<app-data>/skills/managed.json`, the record of skills Hutch installed.
pub const SKILL_MANAGED_VERSION: &str = "1.0.0";
/// `<app-data>/plugins/trust.json`, the publisher keys the person trusts.
pub const PLUGIN_TRUST_VERSION: &str = "1.0.0";
/// Built-in local MCP dry-run / export-bundle document schema version.
pub const MCP_LOCAL_BUNDLE_VERSION: &str = "1.0.0";

/// Vault encrypted store document schema version.
pub const VAULT_STORE_VERSION: &str = "1.0.0";
/// Vault master key-ring JSON document version.
pub const VAULT_KEY_RING_VERSION: &str = "1.0.0";
/// Account-profile store schema version.
pub const ACCOUNTS_SCHEMA_VERSION: &str = "1.0.0";
/// Execution-runtime preference config schema version.
pub const RUNTIME_CONFIG_VERSION: &str = "1.0.0";

/// Hutch Edit Project (Creator Studio media) document schema version.
pub const MEDIA_PROJECT_SCHEMA_VERSION: &str = "1.0.0";
/// Creator Studio content plan / campaign document schema version.
pub const STUDIO_PLAN_SCHEMA_VERSION: &str = "1.0.0";
/// Creator Studio generative video job and provider config schema version.
pub const VIDEOGEN_SCHEMA_VERSION: &str = "1.0.0";
/// Media generation job store schema version.
pub const MEDIA_GENERATION_SCHEMA_VERSION: &str = "1.0.0";
/// Media provider selection/verification document schema version.
pub const MEDIA_PROVIDER_SCHEMA_VERSION: &str = "1.0.0";
/// Web search provider config schema version.
pub const WEBSEARCH_CONFIG_SCHEMA_VERSION: &str = "1.0.0";
