//! Narrow Command Code adapter: binary discovery, isolated HOME + plan key
//! environment, or explicit external-login mode. Never passes `--trust` or a
//! permission bypass flag; Command Code's own ACP permission prompts remain
//! the only path for actions.

use std::path::Path;

use super::engine::{AuthMode, EngineId, EngineLaunch, LaunchInput, process_runtime_dir};
use super::error::CodingError;

pub fn launch(input: &LaunchInput) -> Result<EngineLaunch, CodingError> {
    let binary = super::engine::resolve_binary(EngineId::CommandCode, input.binary.as_deref())?;
    let runtime = process_runtime_dir(&input.app_data, EngineId::CommandCode, &input.process_key);
    std::fs::create_dir_all(&runtime).map_err(|error| {
        CodingError::backend(format!("cannot create Command Code runtime dir: {error}"))
    })?;
    let mut env = vec![
        ("NO_COLOR".to_string(), "1".to_string()),
        ("TERM".to_string(), "dumb".to_string()),
    ];
    if input.zdr {
        env.push(("CMD_ZDR".to_string(), "1".to_string()));
    }
    auth_environment(input, &runtime, &mut env)?;
    Ok(EngineLaunch {
        program: binary,
        args: EngineId::CommandCode
            .launch_args()
            .iter()
            .map(|value| value.to_string())
            .collect(),
        env,
        remove_env: Vec::new(),
        runtime_dir: runtime,
    })
}

fn auth_environment(
    input: &LaunchInput,
    runtime: &Path,
    env: &mut Vec<(String, String)>,
) -> Result<(), CodingError> {
    match input.auth_mode {
        AuthMode::PlanKey => plan_key_environment(input, runtime, env),
        AuthMode::External => Ok(()),
        AuthMode::Proxy => Err(CodingError::new(
            "unsupported_capability",
            "Command Code does not expose the Hutch router as an ACP provider; choose engine_native",
        )),
    }
}

fn plan_key_environment(
    input: &LaunchInput,
    runtime: &Path,
    env: &mut Vec<(String, String)>,
) -> Result<(), CodingError> {
    let key = input
        .plan_key
        .as_deref()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| {
            CodingError::new(
                "engine_auth_required",
                "Command Code has no plan key; add a plan key in Coding engines or use external login",
            )
        })?;
    let home = runtime.join("home");
    for dir in [
        home.join(".config"),
        home.join(".local").join("share"),
        home.join(".local").join("state"),
        home.join(".cache"),
    ] {
        std::fs::create_dir_all(&dir).map_err(|error| {
            CodingError::backend(format!("cannot create isolated Command Code home: {error}"))
        })?;
    }
    env.push(("HOME".to_string(), display(&home)));
    env.push(("USERPROFILE".to_string(), display(&home)));
    env.push((
        "XDG_CONFIG_HOME".to_string(),
        display(&home.join(".config")),
    ));
    env.push((
        "XDG_DATA_HOME".to_string(),
        display(&home.join(".local").join("share")),
    ));
    env.push((
        "XDG_STATE_HOME".to_string(),
        display(&home.join(".local").join("state")),
    ));
    env.push(("XDG_CACHE_HOME".to_string(), display(&home.join(".cache"))));
    env.push(("COMMAND_CODE_API_KEY".to_string(), key.to_string()));
    Ok(())
}

/// Command Code stores its external login under `$HOME/.commandcode`.
/// Detection checks existence only; it never reads or logs the credential.
pub fn external_login_present() -> bool {
    home_dir()
        .map(|home| home.join(".commandcode").join("auth.json").is_file())
        .unwrap_or(false)
}

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
}

fn display(path: &Path) -> String {
    path.to_string_lossy().to_string()
}
