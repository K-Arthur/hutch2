//! Accounts service configuration, state and HTTP startup.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;

use crate::auth::AuthConfig;
use crate::handlers;
use crate::http::{self, Handler, Request, Response, ServerHandle};
use crate::store::Store;
use crate::stripe::StripeConfig;

#[derive(Clone, Default, Deserialize)]
pub struct Config {
    pub listen: String,
    pub data_file: PathBuf,
    #[serde(default)]
    pub stripe_api_base: Option<String>,
    #[serde(default)]
    pub stripe_secret: Option<String>,
    #[serde(default)]
    pub stripe_webhook_secret: Option<String>,
    /// Test-controlled unix-second clock file; unset uses the system clock.
    #[serde(default)]
    pub clock_file: Option<PathBuf>,
    #[serde(default)]
    pub public_origin: Option<String>,
    #[serde(default)]
    pub secure_cookies: bool,
    #[serde(default)]
    pub require_email_verification: bool,
    #[serde(default)]
    pub mail_command: Option<Vec<String>>,
    #[serde(default)]
    pub trusted_proxy: bool,
}

pub struct AccountService {
    pub store: Store,
    pub stripe: Option<StripeConfig>,
    pub clock_file: Option<PathBuf>,
    pub auth: AuthConfig,
}

impl AccountService {
    pub fn open(config: &Config) -> Result<Self, String> {
        let store = Store::open(config.data_file.clone())?;
        let stripe = match (
            &config.stripe_api_base,
            &config.stripe_secret,
            &config.stripe_webhook_secret,
        ) {
            (Some(base), Some(secret), Some(webhook)) => Some(StripeConfig::new(
                base.clone(),
                secret.clone(),
                webhook.clone(),
            )?),
            (None, None, None) => None,
            _ => {
                return Err(
                    "stripe_api_base, stripe_secret and stripe_webhook_secret must be set together"
                        .to_string(),
                );
            }
        };
        let auth = AuthConfig::new(
            config.public_origin.clone(),
            config.secure_cookies,
            config.require_email_verification,
            config.mail_command.clone(),
            config.trusted_proxy,
        )?;
        Ok(Self {
            store,
            stripe,
            clock_file: config.clock_file.clone(),
            auth,
        })
    }

    pub fn now(&self) -> u64 {
        if let Some(path) = &self.clock_file
            && let Ok(text) = std::fs::read_to_string(path)
            && let Ok(value) = text.trim().parse::<u64>()
        {
            return value;
        }
        crate::now_unix()
    }

    pub fn handle(&self, request: &Request) -> Response {
        handlers::route(self, request)
    }
}

pub fn serve(config: Config) -> Result<(ServerHandle, Arc<AccountService>), String> {
    let listen = config.listen.clone();
    let service = Arc::new(AccountService::open(&config)?);
    let handler_service = Arc::clone(&service);
    let handler: Handler = Arc::new(move |request| handler_service.handle(request));
    let server = http::serve(&listen, handler)?;
    Ok((server, service))
}

impl Config {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read the accounts config: {error}"))?;
        serde_json::from_str(&text)
            .map_err(|error| format!("the accounts config is malformed: {error}"))
    }
}
