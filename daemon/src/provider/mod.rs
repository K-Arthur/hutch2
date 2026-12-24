//! Provider routing: C4 provider configuration, live model metadata, per-request
//! routing, request-time cost records, OpenRouter variants/ZDR/keys and the
//! ZeroClaw proxy config renderer.

mod cache;
pub mod capability;
pub(crate) mod config_cache;
mod context;
pub use context::MAX_CONDENSE_REQUEST_TOKENS;
pub mod credentials;
mod decision;
pub mod deepseek;
pub mod directory;
mod encode;
mod execute;
pub mod fetch;
pub mod housekeeping;
pub mod http;
mod http_binary;
mod http_curl;
mod http_stream;
mod http_url;
pub mod metadata;
mod migrate;
mod parse;
mod parse_json;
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

pub use capability::{
    RESPONSES_PROTOCOL, ResponsesApi, STATE_CHAINING_CONTINUATION_LOOP,
    STATE_CHAINING_PREVIOUS_RESPONSE_ID, default_execution_modes, persistent_execution_modes,
};
pub use credentials::{
    CredentialStore, SecretAction, SecretReply, SecretRequest, SystemCredentials,
    allowlist_operations,
};
pub use decision::decision_json;
pub use encode::{bot_key_json, provider_record_to_json};
pub use execute::{
    CHECKER_CRITERIA, IntentCheckCall, IntentCheckOutcome, IntentCheckVote, IntentVote,
    ProxyResponse, Router, RouterError, RunOutcome,
};
pub use fetch::{FetchOptions, fetch_provider};
pub use http::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport, SystemHttp};
pub use metadata::{EndpointRate, LocalModel, ModelSpec};
pub use parse::parse_provider_record;
pub use provision::provision_bot_key;
pub use request::FallbackTrigger;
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
pub use zeroclaw::{RenderedConfig, render, render_seed};
