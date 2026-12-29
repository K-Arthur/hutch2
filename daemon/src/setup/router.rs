use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_policy::{ActionClass, Allowlists, Caps, PolicyConfig};

use crate::bots::config::MAIN_BOT_ID;
use crate::json::Json;
use crate::policy::config::PolicyFiles;
use crate::provider::types::*;
use crate::provider::{
    CredentialStore, Difficulty, HttpTransport, Router, RunRequest, load_router_config,
    router_path, write_router_config,
};
use crate::store::Store;

use super::{SetupError, state};

const CONNECTION_TEST_PROMPT: &str = "Connection test only. Reply with the single word OK.";

pub(super) fn upsert_router(
    app_data: &Path,
    provider: &str,
    model: &str,
    tier: Tier,
) -> Result<(), SetupError> {
    let mut router = if router_path(app_data).exists() {
        load_router_config(app_data)
            .map_err(|error| SetupError::unavailable("router_config_unavailable", error))?
    } else {
        RouterConfig {
            contract_version: CONTRACT_VERSION.to_string(),
            provider_order: Vec::new(),
            difficulty_rules: Vec::new(),
            bots: BTreeMap::new(),
            pinned_notes: BTreeMap::new(),
            intent_checker: None,
        }
    };
    router.provider_order.retain(|id| id != provider);
    router.provider_order.insert(0, provider.to_string());
    upsert_standard_rule(&mut router.difficulty_rules, provider, model, tier);
    router.bots.insert(
        MAIN_BOT_ID.to_string(),
        BotChoice {
            sticky: true,
            provider: Some(provider.to_string()),
            model: Some(model.to_string()),
            variant: None,
            zdr: None,
            persistent: false,
        },
    );
    write_router_config(app_data, &router)
        .map(|_| ())
        .map_err(|error| SetupError::unavailable("router_write_failed", error))
}

fn upsert_standard_rule(rules: &mut Vec<DifficultyRule>, provider: &str, model: &str, tier: Tier) {
    let rule = DifficultyRule {
        id: "standard-onboarding".to_string(),
        difficulty: Difficulty::Standard,
        tier,
        provider: Some(provider.to_string()),
        model: Some(model.to_string()),
        reason: "First-run default; routing can be edited later.".to_string(),
    };
    let index = rules
        .iter()
        .position(|rule| rule.id == "standard-onboarding")
        .or_else(|| {
            rules
                .iter()
                .position(|rule| rule.difficulty == Difficulty::Standard)
        });
    match index {
        Some(index) => rules[index] = rule,
        None => rules.push(rule),
    }
}

pub(super) fn connection_test(
    app_data: &Path,
    store: Arc<Store>,
    transport: Arc<dyn HttpTransport>,
    credentials: Arc<dyn CredentialStore>,
    secret: &str,
) -> Result<Json, SetupError> {
    let router = Router::new(app_data, store, transport, credentials);
    let mut request = RunRequest::new(CONNECTION_TEST_PROMPT);
    request.bot_id = MAIN_BOT_ID.to_string();
    request.difficulty = Difficulty::Standard;
    request.max_tokens = 32;
    router
        .run_task_with_policy(request, &probe_policy())
        .map(|outcome| outcome.to_json())
        .map_err(|error| {
            SetupError::unavailable(
                "connection_test_failed",
                super::redact(&error.message, secret),
            )
        })
}

fn probe_policy() -> PolicyFiles {
    PolicyFiles {
        config: PolicyConfig {
            available: true,
            unavailable_reason: None,
            version: hutch_policy::POLICY_CONFIG_VERSION.to_string(),
            park_ttl_seconds: 300,
            allowlists: Allowlists::empty(),
            caps: Caps::none(),
            barred_classes: BTreeSet::from([ActionClass::Pay, ActionClass::Sign]),
        },
        workspace: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        profile_by_bot: BTreeMap::new(),
        profiles: BTreeMap::new(),
        profile_errors: BTreeMap::new(),
        notes: Vec::new(),
    }
}

pub(super) fn write_connected_marker(
    app_data: &Path,
    provider: &str,
    model: &str,
    kind: &str,
    test_run: &Json,
) -> Result<(), SetupError> {
    let run_id = test_run.get("run_id").cloned().unwrap_or(Json::Null);
    state::update_marker(
        app_data,
        vec![
            ("provider", Json::string(provider)),
            ("model", Json::string(model)),
            ("kind", Json::string(kind)),
            ("connected_at", Json::from(state::now_unix())),
            ("test_run_id", run_id),
            ("skipped_at", Json::Null),
        ],
    )?;
    Ok(())
}
