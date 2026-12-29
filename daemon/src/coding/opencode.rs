//! Narrow OpenCode adapter: isolated XDG layout, config rendering and
//! permission verification. Project configuration stays off until the
//! workspace is explicitly trusted.

use std::path::Path;

use crate::json::Json;

use super::engine::{AuthMode, EngineId, EngineLaunch, LaunchInput, process_runtime_dir};
use super::error::CodingError;

const CONTEXT_LIMIT: i64 = 1_048_576;
const OUTPUT_LIMIT: i64 = 4_096;
const ASKING_PERMISSIONS: [&str; 5] = [
    "edit",
    "bash",
    "webfetch",
    "external_directory",
    "doom_loop",
];

pub fn launch(input: &LaunchInput) -> Result<EngineLaunch, CodingError> {
    let binary = super::engine::resolve_binary(EngineId::OpenCode, input.binary.as_deref())?;
    let runtime = process_runtime_dir(&input.app_data, EngineId::OpenCode, &input.process_key);
    let config_home = runtime.join("config");
    let data_home = runtime.join("data");
    let cache_home = runtime.join("cache");
    let state_home = runtime.join("state");
    create_dirs(&[&config_home, &cache_home, &state_home])?;
    let proxy = input.auth_mode == AuthMode::Proxy;
    if proxy {
        create_dirs(&[&data_home])?;
    }
    let proxy_model = proxy_model(input, proxy)?;
    let config_path = config_home.join("opencode").join("opencode.json");
    let config = config_json(proxy_model, input.proxy_base.as_deref());
    write_config(&config_path, &config)?;
    verify_asking(&config_path)?;
    let env = environment(
        input,
        proxy,
        &config_home,
        &data_home,
        &cache_home,
        &state_home,
    );
    Ok(EngineLaunch {
        program: binary,
        args: EngineId::OpenCode
            .launch_args()
            .iter()
            .map(|value| value.to_string())
            .collect(),
        env,
        remove_env: vec!["OPENCODE_CONFIG".to_string()],
        runtime_dir: runtime,
    })
}

fn create_dirs(dirs: &[&Path]) -> Result<(), CodingError> {
    for dir in dirs {
        std::fs::create_dir_all(dir).map_err(|error| {
            CodingError::backend(format!("cannot create OpenCode runtime dir: {error}"))
        })?;
    }
    Ok(())
}

fn proxy_model(input: &LaunchInput, proxy: bool) -> Result<Option<&str>, CodingError> {
    if !proxy {
        return Ok(None);
    }
    input.router_model.as_deref().map(Some).ok_or_else(|| {
        CodingError::new(
            "config_missing",
            "hutch_router needs a coding model; connect a provider or choose engine_native",
        )
    })
}

fn environment(
    input: &LaunchInput,
    proxy: bool,
    config_home: &Path,
    data_home: &Path,
    cache_home: &Path,
    state_home: &Path,
) -> Vec<(String, String)> {
    let mut env = vec![
        ("XDG_CONFIG_HOME".to_string(), display(config_home)),
        ("XDG_CACHE_HOME".to_string(), display(cache_home)),
        ("XDG_STATE_HOME".to_string(), display(state_home)),
        ("OPENCODE_DISABLE_AUTOUPDATE".to_string(), "1".to_string()),
        ("OPENCODE_DISABLE_CLAUDE_CODE".to_string(), "1".to_string()),
        ("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string()),
    ];
    if proxy {
        env.push(("XDG_DATA_HOME".to_string(), display(data_home)));
        if let Some(token) = &input.proxy_token {
            env.push(("HUTCH_CODING_PROXY_KEY".to_string(), token.clone()));
        }
    } else {
        env.push((
            "HUTCH_OPENCODE_AUTH_MODE".to_string(),
            input.auth_mode.as_str().to_string(),
        ));
    }
    if !input.trusted {
        env.push((
            "OPENCODE_CONFIG_PROJECT_DISABLE".to_string(),
            "1".to_string(),
        ));
    }
    env
}

fn config_json(model: Option<&str>, proxy_base: Option<&str>) -> Json {
    let mut entries = vec![
        ("$schema", Json::string("https://opencode.ai/config.json")),
        ("permission", permission_json()),
        ("share", Json::string("disabled")),
        ("autoupdate", Json::from(false)),
    ];
    if let (Some(model), Some(base)) = (model, proxy_base) {
        entries.push(("model", Json::string(format!("openrouter/{model}"))));
        entries.push(("provider", provider_json(model, base)));
    }
    Json::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn permission_json() -> Json {
    Json::object(vec![
        ("edit", Json::string("ask")),
        ("bash", Json::string("ask")),
        ("webfetch", Json::string("ask")),
        ("external_directory", Json::string("ask")),
        ("doom_loop", Json::string("ask")),
    ])
}

fn provider_json(model_id: &str, proxy_base: &str) -> Json {
    Json::object(vec![(
        "openrouter",
        Json::object(vec![
            (
                "options",
                Json::object(vec![
                    (
                        "apiKey",
                        Json::string(format!("{{env:{}}}", "HUTCH_CODING_PROXY_KEY")),
                    ),
                    ("baseURL", Json::string(proxy_base)),
                ]),
            ),
            (
                "models",
                Json::object(vec![(
                    model_id,
                    Json::object(vec![
                        ("name", Json::string(format!("{model_id} (Hutch coding)"))),
                        (
                            "limit",
                            Json::object(vec![
                                ("context", Json::from(CONTEXT_LIMIT)),
                                ("output", Json::from(OUTPUT_LIMIT)),
                            ]),
                        ),
                    ]),
                )]),
            ),
        ]),
    )])
}

fn write_config(path: &Path, value: &Json) -> Result<(), CodingError> {
    let text = format!("{value}\n");
    crate::supervisor::paths::write_atomic(path, &text).map_err(|error| {
        CodingError::new(
            "config_unavailable",
            format!(
                "cannot write effective OpenCode config {}: {error}",
                path.display()
            ),
        )
    })
}

/// Fails closed unless every consequential OpenCode permission is `ask`.
pub fn verify_asking(path: &Path) -> Result<(), CodingError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CodingError::new(
            "config_missing",
            format!(
                "effective OpenCode config {} is unreadable: {error}",
                path.display()
            ),
        )
    })?;
    let value = crate::json::parse(&text).map_err(|error| {
        CodingError::new(
            "config_invalid",
            format!("effective OpenCode config is malformed: {error}"),
        )
    })?;
    let permission = value.get("permission").ok_or_else(|| {
        CodingError::new(
            "config_missing",
            "effective OpenCode config has no permission block; refusing the auto-approving default",
        )
    })?;
    for name in ASKING_PERMISSIONS {
        if permission.get(name).and_then(Json::as_str) != Some("ask") {
            return Err(CodingError::new(
                "config_not_asking",
                format!("OpenCode permission.{name} is not ask; failing closed"),
            ));
        }
    }
    if let Some(entries) = permission.as_object() {
        for (name, value) in entries {
            if !ASKING_PERMISSIONS.contains(&name.as_str()) && value.as_str() != Some("ask") {
                return Err(CodingError::new(
                    "config_not_asking",
                    format!("OpenCode permission.{name} is not ask; failing closed"),
                ));
            }
        }
    }
    Ok(())
}

fn display(path: &Path) -> String {
    path.to_string_lossy().to_string()
}
