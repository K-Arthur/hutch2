//! Fixed facts of the "Sign in with ChatGPT" plan-usage route, taken from
//! OpenAI's developer documentation (developers.openai.com/siwc) and the
//! issuer's discovery document. Hutch never reuses another product's client
//! ID: the first sign-in registers Hutch's own client through the dynamic
//! entry point and the issued ID is kept for every later sign-in.

use std::sync::Arc;

use crate::provider::{CredentialStore, HttpTransport, SystemCredentials, SystemHttp};

use super::encoding;

pub const PROVIDER_ID: &str = "chatgpt";
pub const DYNAMIC_CLIENT_ID: &str = "dynamic_agent_client";
pub const AGENT_NAME: &str = "Hutch";
pub const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const CALLBACK_PATH: &str = "/auth/callback";
pub const PREFERRED_PORT: u16 = 1455;
pub const CREDENTIAL_REF: &str = "keychain:hutch/chatgpt";

/// The keychain reference for the ChatGPT tokens, honouring the isolated
/// keychain service override the desktop and tests use.
pub fn credential_ref() -> String {
    crate::setup::catalog::key_ref_for(PROVIDER_ID)
}
pub const ATTEMPT_TTL_SECONDS: u64 = 600;

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub issuer: String,
    pub discovery: String,
    pub authorize: String,
    pub token: String,
    pub api_base: String,
}

impl Endpoints {
    pub fn chatgpt() -> Self {
        Self {
            issuer: "https://auth.openai.com".to_string(),
            discovery: "https://auth.openai.com/.well-known/openid-configuration".to_string(),
            authorize: "https://auth.openai.com/api/accounts/authorize".to_string(),
            token: "https://auth.openai.com/api/accounts/oauth/token".to_string(),
            api_base: RESOURCE.to_string(),
        }
    }
}

/// Where fresh state, nonce and PKCE values come from. Production reads the
/// OS source; tests substitute fixed values so signed fixtures can match.
pub trait Entropy: Send + Sync {
    fn value(&self, purpose: &str) -> Result<String, String>;
}

pub struct OsEntropy;

impl Entropy for OsEntropy {
    fn value(&self, _purpose: &str) -> Result<String, String> {
        encoding::random_token(32)
    }
}

/// Everything the flow talks to, so tests can point it at a local fake.
#[derive(Clone)]
pub struct Deps {
    pub endpoints: Endpoints,
    pub transport: Arc<dyn HttpTransport>,
    pub credentials: Arc<dyn CredentialStore>,
    pub entropy: Arc<dyn Entropy>,
    pub preferred_port: u16,
    /// Replacement API bases for plan-key providers, by provider ID.
    /// Empty in production; tests point a provider at a local fake.
    pub plan_bases: Vec<(String, String)>,
}

impl Deps {
    pub fn system() -> Self {
        Self {
            endpoints: Endpoints::chatgpt(),
            transport: Arc::new(SystemHttp),
            credentials: Arc::new(SystemCredentials::new()),
            entropy: Arc::new(OsEntropy),
            preferred_port: PREFERRED_PORT,
            plan_bases: Vec::new(),
        }
    }

    pub fn system_for(app_data: &std::path::Path) -> Self {
        Self {
            credentials: Arc::new(SystemCredentials::for_app_data(app_data)),
            ..Self::system()
        }
    }

    pub fn plan_base(&self, id: &str, default: &str) -> String {
        self.plan_bases
            .iter()
            .find(|(provider, _)| provider == id)
            .map_or_else(|| default.to_string(), |(_, base)| base.clone())
    }
}

pub struct AuthorizeParams<'a> {
    pub client_id: &'a str,
    pub registering: bool,
    pub host_id: &'a str,
    pub redirect_uri: &'a str,
    pub state: &'a str,
    pub nonce: &'a str,
    pub challenge: &'a str,
    pub id_token_hint: Option<&'a str>,
    pub login_hint: Option<&'a str>,
}

pub fn authorize_url(endpoints: &Endpoints, params: &AuthorizeParams<'_>) -> String {
    let mut pairs: Vec<(&str, &str)> = vec![
        ("response_type", "code"),
        ("client_id", params.client_id),
        ("redirect_uri", params.redirect_uri),
        ("scope", SCOPES),
        ("resource", RESOURCE),
        ("state", params.state),
        ("nonce", params.nonce),
        ("code_challenge", params.challenge),
        ("code_challenge_method", "S256"),
        ("ext_agent_host_id", params.host_id),
    ];
    if params.registering {
        pairs.push(("agent_name_hint", AGENT_NAME));
    }
    if let Some(hint) = params.id_token_hint {
        pairs.push(("id_token_hint", hint));
    }
    if let Some(hint) = params.login_hint {
        pairs.push(("login_hint", hint));
    }
    format!("{}?{}", endpoints.authorize, encoding::form(&pairs))
}

pub fn pkce_challenge(verifier: &str) -> String {
    let mut hasher = crate::sha256::Sha256::new();
    hasher.update(verifier.as_bytes());
    encoding::base64url(&hasher.finish())
}

/// A stable host identifier in the urn:uuid form the provider accepts.
pub fn new_host_id() -> Result<String, String> {
    let mut bytes = encoding::random_bytes(16)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn first_sign_in_registers_and_later_ones_reuse_the_issued_client() {
        let endpoints = Endpoints::chatgpt();
        let mut params = AuthorizeParams {
            client_id: DYNAMIC_CLIENT_ID,
            registering: true,
            host_id: "urn:uuid:0",
            redirect_uri: "http://127.0.0.1:1455/auth/callback",
            state: "s",
            nonce: "n",
            challenge: "c",
            id_token_hint: None,
            login_hint: None,
        };
        let first = authorize_url(&endpoints, &params);
        assert!(first.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        assert!(first.contains("client_id=dynamic_agent_client"));
        assert!(first.contains("agent_name_hint=Hutch"));
        assert!(first.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback"));
        assert!(first.contains("chatgpt.tokens.use.direct"));
        assert!(first.contains("resource=https%3A%2F%2Fapi.openai.com%2Fv1"));
        assert!(first.contains("code_challenge_method=S256"));
        params.client_id = "oaiapp_1";
        params.registering = false;
        params.id_token_hint = Some("hint");
        let later = authorize_url(&endpoints, &params);
        assert!(later.contains("client_id=oaiapp_1"));
        assert!(!later.contains("agent_name_hint"));
        assert!(later.contains("id_token_hint=hint"));
    }

    #[test]
    fn host_ids_are_version_4_uuids() {
        let id = new_host_id().expect("host id");
        assert!(id.starts_with("urn:uuid:"));
        assert_eq!(id.len(), "urn:uuid:".len() + 36);
        assert_eq!(&id[23..24], "4");
    }
}
