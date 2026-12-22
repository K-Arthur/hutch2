//! Local account link and cached entitlement (`<app-data>/account/account.json`).

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::json::{self, Json};

use super::model::Entitlement;

pub const ACCOUNT_FILE: &str = "account/account.json";

#[derive(Clone, Debug)]
pub struct Link {
    pub base_url: String,
    pub account_id: String,
    pub account_token: String,
    pub device_id: String,
    pub sync_key: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountError {
    NotLinked,
    Invalid(String),
    Unavailable(String),
    Required(String),
    Inactive(String),
    HouseholdLimit(String),
    Client {
        status: u16,
        code: String,
        message: String,
    },
}

impl fmt::Display for AccountError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLinked => {
                formatter.write_str("this computer is not linked to a Hutch account")
            }
            Self::Invalid(message)
            | Self::Unavailable(message)
            | Self::Required(message)
            | Self::Inactive(message)
            | Self::HouseholdLimit(message) => formatter.write_str(message),
            Self::Client { message, .. } => formatter.write_str(message),
        }
    }
}

impl AccountError {
    pub fn code(&self) -> &str {
        match self {
            Self::NotLinked => "account_required",
            Self::Invalid(_) => "invalid_account",
            Self::Unavailable(_) => "relay_unavailable",
            Self::Required(_) => "account_required",
            Self::Inactive(_) => "subscription_inactive",
            Self::HouseholdLimit(_) => "household_limit_reached",
            Self::Client { code, .. } => code.as_str(),
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::NotLinked | Self::Required(_) | Self::Inactive(_) | Self::HouseholdLimit(_) => {
                403
            }
            Self::Invalid(_) => 400,
            Self::Unavailable(_) => 503,
            Self::Client { status, .. } => *status,
        }
    }
}

#[derive(Clone)]
struct State {
    link: Option<Link>,
    entitlement: Option<Entitlement>,
    load_error: Option<String>,
}

#[derive(Clone)]
pub struct AccountStore {
    app_data: PathBuf,
    path: PathBuf,
    state: Arc<Mutex<State>>,
}

impl AccountStore {
    pub fn open(app_data: &Path) -> Self {
        let path = app_data.join(ACCOUNT_FILE);
        let (state, load_error) = match load(&path) {
            Ok((link, entitlement)) => (
                State {
                    link,
                    entitlement,
                    load_error: None,
                },
                None,
            ),
            Err(message) => (
                State {
                    link: None,
                    entitlement: None,
                    load_error: None,
                },
                Some(message),
            ),
        };
        let mut state = state;
        state.load_error = load_error;
        Self {
            app_data: app_data.to_path_buf(),
            path,
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, AccountError> {
        self.state
            .lock()
            .map_err(|_| AccountError::Unavailable("the account store is unavailable".to_string()))
    }

    pub fn load_error(&self) -> Result<(), AccountError> {
        let state = self.lock()?;
        match &state.load_error {
            Some(message) => Err(AccountError::Unavailable(message.clone())),
            None => Ok(()),
        }
    }

    pub fn current_link(&self) -> Result<Option<Link>, AccountError> {
        self.load_error()?;
        Ok(self.lock()?.link.clone())
    }

    pub fn cached(&self) -> Result<Option<Entitlement>, AccountError> {
        self.load_error()?;
        Ok(self.lock()?.entitlement.clone())
    }

    pub(crate) fn save(
        &self,
        link: Option<Link>,
        entitlement: Option<Entitlement>,
    ) -> Result<(), AccountError> {
        self.load_error()?;
        let mut state = self.lock()?;
        persist(&self.path, link.as_ref(), entitlement.as_ref())
            .map_err(AccountError::Unavailable)?;
        state.link = link;
        state.entitlement = entitlement;
        Ok(())
    }

    pub fn save_link(&self, link: Link, entitlement: Entitlement) -> Result<(), AccountError> {
        self.save(Some(link), Some(entitlement))
    }

    pub fn save_entitlement(&self, entitlement: Entitlement) -> Result<(), AccountError> {
        let mut link = self.current_link()?.ok_or(AccountError::NotLinked)?;
        link.updated_at = super::now_unix();
        self.save(Some(link), Some(entitlement))
    }

    pub fn cached_with_age(&self) -> Result<Option<(Entitlement, u64)>, AccountError> {
        self.load_error()?;
        let state = self.lock()?;
        match (&state.link, &state.entitlement) {
            (Some(link), Some(entitlement)) => Ok(Some((entitlement.clone(), link.updated_at))),
            _ => Ok(None),
        }
    }

    pub fn clear(&self) -> Result<(), AccountError> {
        self.load_error()?;
        let mut state = self.lock()?;
        let path = self.path.clone();
        if path.exists() {
            std::fs::remove_file(&path).map_err(|error| {
                AccountError::Unavailable(format!("cannot unlink the account: {error}"))
            })?;
        }
        state.link = None;
        state.entitlement = None;
        Ok(())
    }

    pub fn view(&self) -> Json {
        let Ok(state) = self.lock() else {
            return unlinked_view();
        };
        if let Some(message) = &state.load_error {
            return Json::object(vec![
                ("linked", Json::Bool(false)),
                ("load_error", Json::string(message)),
                ("entitlement", unlinked_entitlement().to_json()),
            ]);
        }
        let Some(link) = &state.link else {
            return unlinked_view();
        };
        let entitlement = state
            .entitlement
            .clone()
            .unwrap_or_else(unlinked_entitlement);
        Json::object(vec![
            ("linked", Json::Bool(true)),
            ("base_url", Json::string(&link.base_url)),
            ("account_id", Json::string(&link.account_id)),
            ("device_id", Json::string(&link.device_id)),
            ("updated_at", Json::from(link.updated_at)),
            ("sync_key_set", Json::Bool(!link.sync_key.is_empty())),
            ("entitlement", entitlement.to_json()),
        ])
    }
}

pub fn unlinked_entitlement() -> Entitlement {
    Entitlement {
        active: false,
        relay_enabled: false,
        sync_enabled: false,
        plan: None,
        plan_name: "Relay + Sync".to_string(),
        price_label: "Free on your home network".to_string(),
        status: "unlinked".to_string(),
        trial_ends_at: None,
        student_verified_until: None,
        current_period_end: None,
        stopped_at: None,
        stop_reason: Some("no_account".to_string()),
        founder: false,
        supporter: false,
        household: super::model::Household {
            desktops_used: 0,
            desktops_limit: 3,
            phones_used: 0,
            phones_limit: 5,
            devices: Vec::new(),
        },
    }
}

fn unlinked_view() -> Json {
    Json::object(vec![
        ("linked", Json::Bool(false)),
        ("entitlement", unlinked_entitlement().to_json()),
    ])
}

fn load(path: &Path) -> Result<(Option<Link>, Option<Entitlement>), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((None, None)),
        Err(error) => return Err(format!("cannot read the account store: {error}")),
    };
    let value = json::parse(&text).map_err(|_| "the account store is malformed".to_string())?;
    if value.get("linked").and_then(Json::as_bool) != Some(true) {
        return Err("the account store is malformed".to_string());
    }
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| "the account store is malformed".to_string())
    };
    let link = Link {
        base_url: field("base_url")?,
        account_id: field("account_id")?,
        account_token: field("account_token")?,
        device_id: field("device_id")?,
        sync_key: value
            .get("sync_key")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        updated_at: value.get("updated_at").and_then(Json::as_u64).unwrap_or(0),
    };
    let entitlement = value
        .get("entitlement")
        .map(Entitlement::parse)
        .transpose()?;
    Ok((Some(link), entitlement))
}

fn persist(
    path: &Path,
    link: Option<&Link>,
    entitlement: Option<&Entitlement>,
) -> Result<(), String> {
    let Some(link) = link else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create the account directory: {error}"))?;
    }
    let value = Json::object(vec![
        ("linked", Json::Bool(true)),
        ("base_url", Json::string(&link.base_url)),
        ("account_id", Json::string(&link.account_id)),
        ("account_token", Json::string(&link.account_token)),
        ("device_id", Json::string(&link.device_id)),
        ("sync_key", Json::string(&link.sync_key)),
        ("updated_at", Json::from(link.updated_at)),
        (
            "entitlement",
            entitlement.map(Entitlement::to_json).unwrap_or(Json::Null),
        ),
    ]);
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    write_private(&temporary, &value.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("cannot replace the account store: {error}")
    })
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot create the account store: {error}"))?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("cannot write the account store: {error}"))
}
