use super::provider_help::help_text;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{
    self, AuthMethod, CapabilityNeeds, Difficulty, FetchOptions, ModelSpec, ProviderKind, Router,
    RunRequest, SystemCredentials, SystemHttp, Tier, fetch_provider, key_limits_json, load_config,
    load_provider_file, load_providers, provider_path, provider_record_to_json, provision_bot_key,
};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "fetch" => fetch(rest),
        "validate" => validate(rest),
        "limits" => limits(rest),
        "route" => route(rest),
        "run" => run_prompt(rest),
        "provision-key" => provision(rest),
        "help" | "--help" | "-h" => {
            println!("{}", help_text());
            Ok(())
        }
        other => Err(format!(
            "unknown provider command: {other}\n\n{}",
            help_text()
        )),
    }
}

fn fetch(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let provider_id = options
        .value("provider")
        .ok_or("--provider is required for provider fetch")?;
    let existing = load_provider_file(&provider_path(&app_data, provider_id)).ok();
    let kind = options
        .value("kind")
        .map(ProviderKind::parse)
        .transpose()?
        .or_else(|| existing.as_ref().map(|record| record.provider.kind));
    let models = model_specs(&options, existing.as_ref(), kind)?;
    let fetch = FetchOptions {
        provider_id: provider_id.to_string(),
        kind,
        display_name: options.value("display-name").map(str::to_string),
        api_base: options.value("api-base").map(str::to_string),
        auth_method: options
            .value("auth-method")
            .map(AuthMethod::parse)
            .transpose()?,
        credential_ref: options.value("credential-ref").map(str::to_string),
        models,
        sort: options.value("sort").map(str::to_string),
    };
    let record = fetch_provider(
        &app_data,
        fetch,
        &SystemHttp,
        &SystemCredentials::for_app_data(&app_data),
    )?;
    if options.flag("json") {
        println!("{}", provider_record_to_json(&record));
    } else {
        println!(
            "provider={} kind={} fetched_at={} models={}",
            record.provider.id,
            record.provider.kind.as_str(),
            record.fetched_at,
            record.models.len()
        );
        for model in &record.models {
            println!(
                "  {} tier={} context={} max_output={} prompt={} completion={} cache_read={:?} source={} fetched_at={}",
                model.id,
                model.tier.as_str(),
                model.context_length,
                model.max_output_tokens,
                model.pricing.prompt_per_token,
                model.pricing.completion_per_token,
                model.pricing.cache_read_per_token,
                model.pricing.source,
                model.fetched_at.as_deref().unwrap_or("-")
            );
        }
    }
    Ok(())
}

fn model_specs(
    options: &Options,
    existing: Option<&provider::ProviderRecord>,
    kind: Option<ProviderKind>,
) -> Result<Vec<ModelSpec>, String> {
    let mut specs = Vec::new();
    for value in options.values("model") {
        let (id, tier) = match value.split_once('=') {
            Some((id, tier)) => (id, Some(Tier::parse(tier)?)),
            None => (value, None),
        };
        let tier = tier.or_else(|| {
            existing
                .and_then(|record| record.model(id).map(|model| model.tier))
                .or_else(|| kind.filter(|kind| kind.is_local()).map(|_| Tier::Local))
        });
        let tier =
            tier.ok_or_else(|| format!("--model {id}=TIER is required for a hosted model"))?;
        specs.push(ModelSpec {
            id: id.to_string(),
            tier,
        });
    }
    Ok(specs)
}

fn validate(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let config = load_config(&app_data)?;
    let value = Json::object(vec![
        ("valid", Json::from(true)),
        ("providers", Json::Array(validate_providers_json(&config))),
        (
            "difficulty_rules",
            Json::Array(validate_rules_json(&config)),
        ),
        (
            "bots",
            Json::from(
                config
                    .router
                    .bots
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        ),
    ]);
    println!("{value}");
    Ok(())
}

fn validate_providers_json(config: &provider::LoadedConfig) -> Vec<Json> {
    config
        .providers
        .values()
        .map(|record| {
            let models = record.models.iter().map(model_validate_json).collect();
            Json::object(vec![
                ("id", Json::string(&record.provider.id)),
                ("kind", Json::string(record.provider.kind.as_str())),
                ("api_base", Json::string(&record.provider.api_base)),
                ("models", Json::Array(models)),
                ("zdr", Json::string(&record.zdr.note)),
                ("zdr_enabled", Json::from(record.zdr.enabled)),
            ])
        })
        .collect()
}

fn model_validate_json(model: &provider::ModelMetadata) -> Json {
    Json::object(vec![
        ("id", Json::string(&model.id)),
        ("tier", Json::string(model.tier.as_str())),
        ("context_length", Json::from(model.context_length)),
        ("max_output_tokens", Json::from(model.max_output_tokens)),
        (
            "prompt_per_token",
            Json::from(model.pricing.prompt_per_token),
        ),
        (
            "completion_per_token",
            Json::from(model.pricing.completion_per_token),
        ),
        (
            "cache_read_per_token",
            Json::from(model.pricing.cache_read_per_token),
        ),
        ("pricing_source", Json::string(&model.pricing.source)),
        ("metadata_source", Json::string(&model.metadata_source)),
        ("fetched_at", Json::from(model.fetched_at.clone())),
    ])
}

fn validate_rules_json(config: &provider::LoadedConfig) -> Vec<Json> {
    config
        .router
        .difficulty_rules
        .iter()
        .map(|rule| {
            Json::object(vec![
                ("id", Json::string(&rule.id)),
                ("difficulty", Json::string(rule.difficulty.as_str())),
                ("tier", Json::string(rule.tier.as_str())),
                ("provider", Json::from(rule.provider.clone())),
                ("model", Json::from(rule.model.clone())),
                ("reason", Json::string(&rule.reason)),
            ])
        })
        .collect()
}

fn limits(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let providers = load_providers(&app_data)?;
    let value = key_limits_json(&providers);
    if options.flag("json") {
        println!("{value}");
    } else {
        for provider in providers.values() {
            println!(
                "provider={} zdr={} scope={} excludes={} note={}",
                provider.provider.id,
                provider.zdr.enabled,
                provider.zdr.scope,
                provider.zdr.excludes.join(","),
                provider.zdr.note
            );
            for key in &provider.bot_keys {
                println!(
                    "  bot={} key_ref={} provider_limit_usd={} enforced_by={} hutch_cap_usd={}",
                    key.bot_id,
                    key.key_ref,
                    key.provider_spend_limit_usd,
                    key.limit_enforced_by,
                    key.hutch_cap_usd
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "-".to_string())
                );
            }
        }
    }
    Ok(())
}

fn route(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let request = run_request(&options)?;
    let router = build_router(&options)?;
    let decision = router.route(&request).map_err(|error| error.message)?;
    println!("{}", provider::decision_json(&decision, &request));
    Ok(())
}

fn run_prompt(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let request = run_request(&options)?;
    let router = build_router(&options)?;
    let outcome = router.run_task(request).map_err(|error| error.message)?;
    if options.flag("json") {
        println!("{}", outcome.to_json());
    } else {
        println!(
            "run={} provider={} requested_model={} served_model={} endpoint={} cost={} generation={} fallback={}",
            outcome.run_id,
            outcome.provider,
            outcome.requested_model,
            outcome.served_model,
            outcome.serving_endpoint.as_deref().unwrap_or("-"),
            outcome
                .computed_usd
                .map(|value| format!("${value:.12}"))
                .unwrap_or_else(|| "unknown".to_string()),
            outcome.generation_id.as_deref().unwrap_or("-"),
            outcome.fallback_used
        );
        println!(
            "tokens={}/{} cache_reads={} cache_mechanism={}",
            outcome.input_tokens,
            outcome.output_tokens,
            outcome
                .cached_input_tokens
                .map(|value| value.to_string())
                .unwrap_or_else(|| "unavailable".to_string()),
            outcome.cache_mechanism.as_str()
        );
        println!("reason: {}", outcome.reason);
        println!("content: {}", outcome.content);
    }
    Ok(())
}

fn run_request(options: &Options) -> Result<RunRequest, String> {
    let prompt = options
        .value("prompt")
        .ok_or("--prompt is required")?
        .to_string();
    let mut request = RunRequest::new(prompt);
    request.bot_id = options.value("bot").unwrap_or("default").to_string();
    request.system = options.value("system").unwrap_or("").to_string();
    request.memory = options.value("memory").unwrap_or("").to_string();
    request.skills = options.value("skills").unwrap_or("").to_string();
    request.volatile_context = options
        .values("context")
        .into_iter()
        .map(str::to_string)
        .collect();
    request.difficulty = match options.value("difficulty") {
        Some(value) => Difficulty::parse(value)?,
        None => Difficulty::Standard,
    };
    request.needs = CapabilityNeeds {
        tools: options.flag("needs-tools"),
        structured_outputs: options.flag("needs-structured-outputs"),
        min_context: options
            .value("min-context")
            .map(|value| {
                value
                    .parse::<u32>()
                    .map_err(|_| "--min-context must be a number".to_string())
            })
            .transpose()?,
        modality: options.value("modality").map(str::to_string),
        tool_images: false,
        streaming: false,
        persistent: false,
    };
    request.user_visible = !options.flag("background");
    request.zdr = options.flag("zdr");
    request.variant = options.value("variant").map(normalize_variant);
    request.max_tokens = options.u64("max-tokens", 256)? as u32;
    request.reasoning_effort = options.value("reasoning-effort").map(str::to_string);
    Ok(request)
}

fn normalize_variant(value: &str) -> String {
    if value.starts_with(':') {
        value.to_string()
    } else {
        format!(":{value}")
    }
}

fn build_router(options: &Options) -> Result<Router, String> {
    let app_data = options.app_data()?;
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let credentials = Arc::new(SystemCredentials::for_app_data(&app_data));
    Ok(Router::new(
        app_data,
        store,
        Arc::new(SystemHttp),
        credentials,
    ))
}

fn provision(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let provider_id = options
        .value("provider")
        .ok_or("--provider is required for provider provision-key")?;
    let bot_id = options
        .value("bot")
        .ok_or("--bot is required for provider provision-key")?;
    let limit = options
        .value("limit")
        .ok_or("--limit is required for provider provision-key")?
        .parse::<f64>()
        .map_err(|_| "--limit must be a number".to_string())?;
    let management_ref = options
        .value("management-key-ref")
        .ok_or("--management-key-ref is required for provider provision-key")?;
    let hutch_cap = options
        .value("hutch-cap")
        .map(|value| {
            value
                .parse::<f64>()
                .map_err(|_| "--hutch-cap must be a number".to_string())
        })
        .transpose()?;
    let key = provision_bot_key(
        &app_data,
        provider_id,
        bot_id,
        limit,
        management_ref,
        hutch_cap,
        &SystemHttp,
        &SystemCredentials::for_app_data(&app_data),
    )?;
    println!("{}", provider::bot_key_json(&key));
    Ok(())
}
