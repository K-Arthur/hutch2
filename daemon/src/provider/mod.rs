//! Provider routing: C4 provider configuration, live model metadata, per-request
//! routing, request-time cost records, OpenRouter variants/ZDR/keys and the
//! ZeroClaw proxy config renderer.

pub mod effort;
mod effort_wire;
pub mod image;
pub mod multimodal;
pub mod off_peak;
pub mod registry;
mod registry_presets;
mod registry_window;
pub mod roles;
mod route_resolve;

pub mod auth;
mod auth_header;
mod cache;
pub mod capability;
pub mod capability_matrix;
pub mod catalog;
mod catalog_models;
mod catalog_view;
pub mod cli_runtime;
pub(crate) mod config_cache;
mod context;
pub mod definition;
pub mod error;
pub mod matrix;
pub mod model;
pub mod network;
pub mod protocol;
pub mod runtime;
pub mod runtime_cli;
mod runtime_store;
pub use context::MAX_CONDENSE_REQUEST_TOKENS;
pub mod credentials;
mod decision;
pub mod deepseek;
pub mod directory;
mod encode;
mod execute;
pub mod fetch;
mod gemini;
pub mod housekeeping;
pub mod http;
mod http_binary;
mod http_curl;
mod http_headers;
mod http_stream;
mod http_url;
pub mod metadata;
mod migrate;
mod parse;
mod parse_json;
mod parse_v13;
pub(crate) mod pinned;
pub mod policy_caps;
mod pricing;
mod prompt;
pub mod provision;
pub mod proxy;
mod request;
mod request_body;
pub mod responses;
mod router_config;
pub mod routing;
mod selection;
pub mod store_config;
mod types_defaults;
pub use prompt::CacheMechanism;
pub mod types;
pub mod validate;
mod validate_router;
mod validate_v14;
pub mod zeroclaw;

pub use auth::{AccountProfile, AuthKind, CredentialState, RefreshGate, StoredAccounts};
pub use capability::{
    RESPONSES_PROTOCOL, ResponsesApi, STATE_CHAINING_CONTINUATION_LOOP,
    STATE_CHAINING_PREVIOUS_RESPONSE_ID, default_execution_modes, persistent_execution_modes,
};
pub use credentials::{
    CredentialStore, SecretAction, SecretReply, SecretRequest, SystemCredentials,
    allowlist_operations,
};
pub use decision::decision_json;
pub use effort::{CanonicalEffort, EffectiveEffort, ResolvedEffort};
pub use encode::{bot_key_json, model_json, provider_info_json, provider_record_to_json};
pub use error::{
    ProviderErrorInfo, ProviderErrorKind, RetryClass, RetryPolicy,
    normalize_http_error_with_headers, parse_retry_after,
};
pub use execute::{
    CHECKER_CRITERIA, IntentCheckCall, IntentCheckOutcome, IntentCheckVote, IntentVote,
    ProxyResponse, Router, RouterError, RunOutcome,
};
pub use fetch::{FetchOptions, fetch_provider};
pub use http::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport, SystemHttp};
pub use image::ImageBlock;
pub use metadata::{EndpointRate, LocalModel, ModelSpec};
pub use multimodal::{ContentBlock, ToolResultMessage};
pub use off_peak::{OffPeakDecision, OffPeakPolicy};
pub use parse::parse_provider_record;
pub use provision::provision_bot_key;
pub use registry::{ModelCapabilities, ModelPreset};
pub use registry_window::OffPeakWindow;
pub use request::FallbackTrigger;
pub use roles::{RoleRoute, RoleRouting};
pub use router_config::parse_router_config;
pub use routing::{
    CapabilityNeeds, DEFAULT_MAX_OUTPUT_TOKENS, EffectiveRouting, RouteDecision, RunRequest,
    output_ceiling, resolve_route,
};
pub use selection::{capability_note, supports_needs};
pub use store_config::{
    LoadedConfig, load_config, load_provider_file, load_providers, load_router_config,
    provider_path, providers_dir, router_path, write_provider_record, write_router_config,
};
pub use types::*;
pub use validate::validate_provider_record;
pub use validate_router::{key_limits_json, validate_router_config};
pub use zeroclaw::{
    RenderedConfig, render, render_for_engine, render_seed, render_seed_with, render_with,
};
