//! Engine installation, authentication detection and status views.

use std::path::PathBuf;

use crate::json::Json;

use super::commandcode;
use super::engine::EngineId;
use super::{CodingWorkspace, lock};

pub struct AuthOption {
    pub id: &'static str,
    pub available: bool,
    pub note: String,
}

pub struct EngineState {
    pub engine: EngineId,
    pub binary: Option<PathBuf>,
    pub version: Option<String>,
    pub authenticated: bool,
    pub status: &'static str,
    pub auth: Vec<AuthOption>,
}

pub fn inspect(service: &CodingWorkspace, engine: EngineId) -> EngineState {
    let configured = match engine {
        EngineId::OpenCode => service.settings.opencode_binary.as_deref(),
        EngineId::CommandCode => service.settings.command_code_binary.as_deref(),
    };
    let binary = super::engine::resolve_binary(engine, configured).ok();
    let version = binary.as_deref().and_then(super::engine::binary_version);
    let auth = auth_options(service, engine);
    let authenticated = auth.iter().any(|option| option.available);
    let status = if binary.is_none() {
        "not_installed"
    } else if authenticated {
        "ready"
    } else {
        "needs_auth"
    };
    EngineState {
        engine,
        binary,
        version,
        authenticated,
        status,
        auth,
    }
}

pub fn auth_options(service: &CodingWorkspace, engine: EngineId) -> Vec<AuthOption> {
    match engine {
        EngineId::OpenCode => {
            let router = router_model_available(service);
            let external = opencode_user_auth_present();
            vec![
                AuthOption {
                    id: "proxy",
                    available: router,
                    note: if router {
                        "Hutch router through your configured model provider".to_string()
                    } else {
                        "Connect a model provider first to route through the Hutch router"
                            .to_string()
                    },
                },
                AuthOption {
                    id: "external",
                    available: external,
                    note: if external {
                        "Uses your OpenCode login and data folder".to_string()
                    } else {
                        "Run `opencode auth login` in a terminal first".to_string()
                    },
                },
            ]
        }
        EngineId::CommandCode => {
            let key = command_code_key_available(service);
            let external = commandcode::external_login_present();
            vec![
                AuthOption {
                    id: "plan_key",
                    available: key,
                    note: "Stored in the OS keychain, passed as COMMAND_CODE_API_KEY at spawn"
                        .to_string(),
                },
                AuthOption {
                    id: "external",
                    available: external,
                    note: "Shares ~/.commandcode sessions and trusted folders; opt-in only"
                        .to_string(),
                },
            ]
        }
    }
}

pub fn router_model_available(service: &CodingWorkspace) -> bool {
    crate::supervisor::coding::settings::select_model(&service.app_data, "default").is_ok()
}

pub fn opencode_user_auth_present() -> bool {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME")
        && std::path::Path::new(&data)
            .join("opencode/auth.json")
            .is_file()
    {
        return true;
    }
    home_dir()
        .map(|home| home.join(".local/share/opencode/auth.json").is_file())
        .unwrap_or(false)
}

pub fn command_code_key_available(service: &CodingWorkspace) -> bool {
    let Some(provider) = crate::subscription::plan_key::provider("commandcode") else {
        return false;
    };
    let reference = crate::subscription::plan_key::credential_ref(&provider);
    service.credentials.plan_key_resolve(&reference).is_ok()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn state_json(service: &CodingWorkspace, state: &EngineState) -> Json {
    let probe = lock(&service.inner)
        .probes
        .get(state.engine.as_str())
        .cloned();
    Json::object(vec![
        ("id", Json::string(state.engine.as_str())),
        ("display_name", Json::string(state.engine.display_name())),
        ("installed", Json::from(state.binary.is_some())),
        (
            "binary",
            Json::from(
                state
                    .binary
                    .as_ref()
                    .map(|path| path.to_string_lossy().to_string()),
            ),
        ),
        ("version", Json::from(state.version.clone())),
        ("authenticated", Json::from(state.authenticated)),
        ("status", Json::string(state.status)),
        (
            "auth_modes",
            Json::Array(
                state
                    .auth
                    .iter()
                    .map(|option| {
                        Json::object(vec![
                            ("id", Json::string(option.id)),
                            ("available", Json::from(option.available)),
                            ("note", Json::string(&option.note)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("probe", probe.unwrap_or(Json::Null)),
    ])
}
