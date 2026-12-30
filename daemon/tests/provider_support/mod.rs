#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use hutch_daemon::json::{self, Json};

mod mock;
use hutch_daemon::provider::types::*;
use hutch_daemon::provider::{
    CredentialStore, Router, RunRequest, SecretAction, SecretReply, SecretRequest, SystemHttp,
    write_provider_record, write_router_config,
};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;
pub use mock::*;

pub struct TestDir {
    path: PathBuf,
}

impl TestDir {
    pub fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        // The clock alone is not unique across parallel tests.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hutch-provider-{name}-{}-{nanos}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("test dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn app_data(&self) -> PathBuf {
        self.path.join("app-data")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[derive(Default)]
pub struct MemoryCredentials {
    values: Mutex<BTreeMap<String, String>>,
}

impl MemoryCredentials {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(self, reference: &str, secret: &str) -> Self {
        self.insert(reference, secret);
        self
    }

    pub fn insert(&self, reference: &str, secret: &str) {
        self.values
            .lock()
            .expect("credentials")
            .insert(reference.to_string(), secret.to_string());
    }

    pub fn contains_secret(&self, secret: &str) -> bool {
        self.values
            .lock()
            .expect("credentials")
            .values()
            .any(|value| value == secret)
    }
}

impl CredentialStore for MemoryCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let mut values = self.values.lock().expect("credentials");
        let reference = request.reference();
        match request.action() {
            SecretAction::Resolve => values
                .get(reference)
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| format!("credential {reference} is not in memory")),
            SecretAction::Store => {
                let secret = request
                    .secret()
                    .ok_or_else(|| "store request has no secret".to_string())?;
                values.insert(reference.to_string(), secret.to_string());
                Ok(SecretReply::Stored)
            }
            SecretAction::Remove => Ok(SecretReply::Removed(values.remove(reference).is_some())),
            SecretAction::Present => Ok(SecretReply::Present(values.contains_key(reference))),
        }
    }
}

pub fn model(
    id: &str,
    tier: Tier,
    context_length: u32,
    prompt: f64,
    completion: f64,
    parameters: &[&str],
    tool_formats: &[&str],
) -> ModelMetadata {
    ModelMetadata {
        id: id.to_string(),
        display_name: id.to_string(),
        metadata_source: "live".to_string(),
        fetched_at: Some("2026-12-15T00:00:00Z".to_string()),
        context_length,
        max_output_tokens: 1000,
        hard_limit_tokens: None,
        compaction_trigger_tokens: None,
        output_cap_tokens: None,
        tier,
        pricing: Pricing {
            currency: "USD".to_string(),
            source: "provider_models_api".to_string(),
            fetched_at: "2026-12-15T00:00:00Z".to_string(),
            prompt_per_token: prompt,
            completion_per_token: completion,
            cache_read_per_token: Some(prompt / 2.0),
            cache_write_per_token: None,
            endpoint: None,
            model_level: true,
        },
        supported_parameters: parameters.iter().map(|value| value.to_string()).collect(),
        modalities: vec!["text".to_string()],
        caching: Caching {
            supported: false,
            modes: Vec::new(),
            min_tokens: None,
            cache_read_priced: true,
        },
        tool_formats: tool_formats.iter().map(|value| value.to_string()).collect(),
        execution_modes: hutch_daemon::provider::capability::default_execution_modes(),
        responses_api: None,
        ..Default::default()
    }
}
pub fn local_model(id: &str, context_length: u32) -> ModelMetadata {
    let mut value = model(id, Tier::Local, context_length, 0.0, 0.0, &[], &["none"]);
    value.pricing.source = "pinned".to_string();
    value.pricing.cache_read_per_token = Some(0.0);
    value.caching.cache_read_priced = true;
    value
}

pub fn provider_record(
    id: &str,
    kind: ProviderKind,
    api_base: &str,
    credential_ref: &str,
    models: Vec<ModelMetadata>,
) -> ProviderRecord {
    ProviderRecord {
        contract_version: CONTRACT_VERSION.to_string(),
        provider: ProviderInfo {
            id: id.to_string(),
            kind,
            display_name: id.to_string(),
            api_base: api_base.to_string(),
            auth: ProviderAuth {
                method: if kind.is_local() {
                    AuthMethod::None
                } else {
                    AuthMethod::ApiKey
                },
                credential_ref: credential_ref.to_string(),
            },
            ..Default::default()
        },
        fetched_at: "2026-12-15T00:00:00Z".to_string(),
        models,
        routing: default_routing(),
        fallbacks: Vec::new(),
        variants: default_variants(kind),
        zdr: default_zdr(kind),
        bot_keys: Vec::new(),
    }
}

pub fn rule(id: &str, difficulty: Difficulty, tier: Tier, reason: &str) -> DifficultyRule {
    DifficultyRule {
        id: id.to_string(),
        difficulty,
        tier,
        provider: None,
        model: None,
        reason: reason.to_string(),
    }
}

pub fn default_rules() -> Vec<DifficultyRule> {
    vec![
        rule(
            "trivial-cheap",
            Difficulty::Trivial,
            Tier::Cheap,
            "trivial uses cheap",
        ),
        rule(
            "standard-balanced",
            Difficulty::Standard,
            Tier::Balanced,
            "standard uses balanced",
        ),
        rule(
            "hard-strong",
            Difficulty::Hard,
            Tier::Frontier,
            "hard uses strong",
        ),
    ]
}

pub fn router_config(
    provider_order: &[&str],
    rules: Vec<DifficultyRule>,
    bots: BTreeMap<String, BotChoice>,
) -> RouterConfig {
    RouterConfig {
        contract_version: CONTRACT_VERSION.to_string(),
        provider_order: provider_order
            .iter()
            .map(|value| value.to_string())
            .collect(),
        difficulty_rules: rules,
        bots,
        pinned_notes: BTreeMap::new(),
        intent_checker: None,
    }
}

pub fn write_policy(app_data: &Path, workspace: &Path, caps: &str) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let policy = format!(
        r#"{{
          "policy_version": "1.0.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}]
          }},
          "caps": {caps},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

pub fn setup(app_data: &Path, providers: Vec<ProviderRecord>, router: RouterConfig) {
    write_policy(
        app_data,
        &app_data.join("workspace"),
        r#"{"per_run_usd": 0.5}"#,
    );
    for record in &providers {
        write_provider_record(app_data, record).expect("write provider");
    }
    write_router_config(app_data, &router).expect("write router");
}

pub fn open_store(app_data: &Path) -> Arc<Store> {
    Arc::new(Store::open(paths::transcript_path(app_data)).expect("store"))
}

pub fn make_router(
    app_data: &Path,
    store: Arc<Store>,
    credentials: Arc<MemoryCredentials>,
) -> Router {
    Router::new(app_data, store, Arc::new(SystemHttp), credentials)
}

pub fn read_json(path: &Path) -> Json {
    json::parse(&std::fs::read_to_string(path).expect("read json")).expect("parse json")
}

pub fn field<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current.get(key).expect("json path");
    }
    current
}

pub fn run_id(outcome: &Json) -> String {
    outcome
        .get("run_id")
        .and_then(Json::as_str)
        .expect("run_id")
        .to_string()
}

pub fn openrouter_record(url: &str, models: Vec<ModelMetadata>) -> ProviderRecord {
    provider_record(
        "openrouter",
        ProviderKind::OpenRouter,
        &format!("{url}/v1"),
        "env:OPENROUTER_TEST",
        models,
    )
}

pub fn openrouter_credentials() -> Arc<MemoryCredentials> {
    Arc::new(MemoryCredentials::new().with("env:OPENROUTER_TEST", "open-secret"))
}

pub fn openrouter_server(provider_name: &'static str) -> MockServer {
    let prompt_price = 0.00000002;
    let completion_price = 0.0000005;
    let cache_price = 0.000000015;
    MockServer::start(Arc::new(move |req| {
        if req.path.contains("/endpoints") {
            return MockResponse::json(endpoints_body(
                provider_name,
                prompt_price,
                completion_price,
                cache_price,
            ));
        }
        let body = req.json();
        let model = body
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let serving = if model.contains("ghost") {
            "Ghost"
        } else {
            provider_name
        };
        let cost = if serving == "Ghost" {
            None
        } else {
            Some(100.0 * prompt_price + 10.0 * completion_price)
        };
        MockResponse::json(chat_body(
            "gen-1",
            &model,
            Some(serving),
            "PONG",
            100,
            10,
            0,
            cost,
        ))
    }))
}

pub fn run_trivial(router: &Router, prompt: &str) -> Json {
    let mut request = RunRequest::new(prompt);
    request.difficulty = Difficulty::Trivial;
    router.run_task(request).expect("run").to_json()
}

pub fn temp_path(dir: &TestDir, name: &str) -> PathBuf {
    dir.path().join(name)
}

/// Writes a valid agent config so policy scope tests exercise a known bot.
pub fn write_bot_config(app_data: &Path, id: &str, workspace: &Path, tools: &[&str]) {
    std::fs::create_dir_all(app_data.join("bots")).expect("bots dir");
    let s = Json::string;
    let o = Json::object;
    let list: Vec<Json> = tools.iter().map(|tool| Json::string(*tool)).collect();
    let bot = o(vec![
        ("schema_version", s("1.0.0")),
        ("id", s(id)),
        ("name", s(&format!("Bot {id}"))),
        ("face", s("robot")),
        ("job_description", s("test")),
        ("persona", s("test")),
        ("tools", Json::Array(list)),
        ("workspace", s(&workspace.to_string_lossy())),
        ("schedule", o(vec![("kind", s("manual"))])),
        ("triggers", Json::Array(Vec::new())),
        ("memory", o(vec![("shared_with", Json::Array(Vec::new()))])),
    ]);
    let path = app_data.join("bots").join(format!("{id}.json"));
    std::fs::write(path, bot.to_string()).expect("write bot");
}
