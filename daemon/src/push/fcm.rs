//! FCM HTTP v1 sender with OAuth2 service-account authentication.
//!
//! The service-account JSON key is resolved through the existing credential
//! store from a keychain or env reference; it never lands in app data or logs.
//! Access tokens are cached in memory until shortly before expiry, and error
//! strings carry HTTP statuses only (never the key, assertion, access token or
//! device token).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::json::{self, Json};
use crate::provider::{CredentialStore, HttpRequest, HttpTransport};

use super::notice::ApprovalNotice;
use super::signer::{JwtSigner, base64url};

pub use super::account::ServiceAccount;

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const FCM_BASE: &str = "https://fcm.googleapis.com/v1/projects";

#[derive(Clone, Debug)]
pub enum SendFailure {
    Unregistered,
    Other(String),
}

struct CachedToken {
    token: String,
    expires_at: Instant,
}

pub struct FcmClient {
    transport: Arc<dyn HttpTransport>,
    signer: Arc<dyn JwtSigner>,
    credentials: Arc<dyn CredentialStore>,
    reference: String,
    cache: Mutex<Option<CachedToken>>,
}

impl FcmClient {
    pub fn new(
        transport: Arc<dyn HttpTransport>,
        signer: Arc<dyn JwtSigner>,
        credentials: Arc<dyn CredentialStore>,
        reference: String,
    ) -> Self {
        Self {
            transport,
            signer,
            credentials,
            reference,
            cache: Mutex::new(None),
        }
    }

    pub fn account(&self) -> Result<ServiceAccount, String> {
        let text = self
            .credentials
            .fcm_credential_resolve(&self.reference)
            .map_err(|error| format!("the FCM credential is unavailable: {error}"))?;
        ServiceAccount::parse(&text)
    }

    pub fn send(
        &self,
        account: &ServiceAccount,
        device_token: &str,
        notice: &ApprovalNotice,
    ) -> Result<(), SendFailure> {
        let token = self.access_token(account).map_err(SendFailure::Other)?;
        let url = format!("{FCM_BASE}/{}/messages:send", account.project_id);
        let body = notice.fcm_payload(device_token).to_string();
        let request = HttpRequest {
            method: "POST".to_string(),
            url,
            headers: vec![
                ("Authorization".to_string(), format!("Bearer {token}")),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body: Some(body),
        };
        let response = self.transport.send(&request).map_err(SendFailure::Other)?;
        match response.status {
            200 => Ok(()),
            404 => Err(SendFailure::Unregistered),
            401 => {
                self.invalidate();
                Err(SendFailure::Other(
                    "FCM rejected the access token (HTTP 401)".to_string(),
                ))
            }
            status => Err(SendFailure::Other(format!(
                "FCM send failed with HTTP {status}"
            ))),
        }
    }

    fn access_token(&self, account: &ServiceAccount) -> Result<String, String> {
        let cached = {
            let guard = self
                .cache
                .lock()
                .map_err(|_| "the FCM token cache is unavailable".to_string())?;
            guard
                .as_ref()
                .filter(|entry| Instant::now() < entry.expires_at)
                .map(|entry| entry.token.clone())
        };
        if let Some(token) = cached {
            return Ok(token);
        }
        let (token, expires_at) = self.obtain_token(account)?;
        let mut guard = self
            .cache
            .lock()
            .map_err(|_| "the FCM token cache is unavailable".to_string())?;
        *guard = Some(CachedToken {
            token: token.clone(),
            expires_at,
        });
        Ok(token)
    }

    fn invalidate(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
    }

    fn obtain_token(&self, account: &ServiceAccount) -> Result<(String, Instant), String> {
        let assertion = self.assertion(account)?;
        let body = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let request = HttpRequest {
            method: "POST".to_string(),
            url: account.token_uri.clone(),
            headers: vec![(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )],
            body: Some(body),
        };
        let response = self.transport.send(&request)?;
        if response.status != 200 {
            return Err(format!(
                "FCM token exchange failed with HTTP {}",
                response.status
            ));
        }
        parse_token_response(&response.body)
    }

    fn assertion(&self, account: &ServiceAccount) -> Result<String, String> {
        let issued_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "the system clock is before the Unix epoch".to_string())?
            .as_secs();
        let header = Json::object(vec![
            ("alg", Json::string("RS256")),
            ("typ", Json::string("JWT")),
        ]);
        let claims = Json::object(vec![
            ("iss", Json::string(&account.client_email)),
            ("scope", Json::string(SCOPE)),
            ("aud", Json::string(&account.token_uri)),
            ("iat", Json::from(issued_at)),
            ("exp", Json::from(issued_at + 3_600)),
        ]);
        let signing_input = format!(
            "{}.{}",
            base64url(header.to_string().as_bytes()),
            base64url(claims.to_string().as_bytes())
        );
        let signature = self
            .signer
            .sign_rs256(&account.private_key, signing_input.as_bytes())?;
        Ok(format!("{signing_input}.{}", base64url(&signature)))
    }
}

fn parse_token_response(body: &str) -> Result<(String, Instant), String> {
    let value =
        json::parse(body).map_err(|_| "the FCM token exchange response is not JSON".to_string())?;
    let token = value
        .get("access_token")
        .and_then(Json::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "the FCM token exchange response has no access_token".to_string())?;
    let expires_in = value
        .get("expires_in")
        .and_then(Json::as_u64)
        .unwrap_or(3_600);
    let usable = expires_in.saturating_sub(60).max(1);
    Ok((
        token.to_string(),
        Instant::now() + Duration::from_secs(usable),
    ))
}
