//! FCM HTTP v1 forwarding with a single-flighted OAuth2 token fetch.
//!
//! The relay never logs tokens, keys, response bodies or device tokens. The
//! forwarded message is data-only and carries only the opaque ciphertext.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use super::fcm_message::{
    ServiceAccount, message_body, parse_service_account, parse_token_response,
};
use crate::client::{HttpRequest, HttpTransport};
use crate::config::ResolvedFcm;
use crate::jwt::{RsaSigner, base64url};
use crate::metrics::PushOutcome;
use crate::provider::PushMeta;
use crate::provider::now_epoch_seconds;
use crate::seal::RoutingClaims;

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

struct CachedToken {
    token: String,
    expires_at: Instant,
}

struct TokenState {
    cached: Option<CachedToken>,
    refreshing: bool,
}

pub struct FcmClient {
    config: ResolvedFcm,
    transport: Arc<dyn HttpTransport>,
    signer: Arc<dyn RsaSigner>,
    state: Mutex<TokenState>,
    wake: Condvar,
}

impl FcmClient {
    pub fn new(
        config: ResolvedFcm,
        transport: Arc<dyn HttpTransport>,
        signer: Arc<dyn RsaSigner>,
    ) -> Self {
        Self {
            config,
            transport,
            signer,
            state: Mutex::new(TokenState {
                cached: None,
                refreshing: false,
            }),
            wake: Condvar::new(),
        }
    }

    pub fn config(&self) -> &ResolvedFcm {
        &self.config
    }

    pub fn send(
        &self,
        claims: &RoutingClaims,
        ciphertext: &[u8],
        meta: &PushMeta,
    ) -> Result<PushOutcome, String> {
        let token = self.access_token()?;
        let body = message_body(claims, ciphertext, meta)?;
        let request = HttpRequest {
            method: "POST".to_string(),
            url: format!(
                "{}/{}/messages:send",
                self.config.base_url, self.config.project_id
            ),
            headers: vec![
                ("Authorization".to_string(), format!("Bearer {token}")),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body,
        };
        let response = self.transport.send(&request)?;
        match response.status {
            200 => Ok(PushOutcome::Ok),
            404 | 410 => Ok(PushOutcome::Gone),
            401 => {
                self.invalidate();
                Err("FCM rejected the access token (HTTP 401)".to_string())
            }
            status => Err(format!("FCM send failed with HTTP {status}")),
        }
    }

    fn access_token(&self) -> Result<String, String> {
        loop {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| "the FCM token cache is unavailable".to_string())?;
            if let Some(cached) = &guard.cached
                && Instant::now() < cached.expires_at
            {
                return Ok(cached.token.clone());
            }
            if guard.refreshing {
                let (next, _) = self
                    .wake
                    .wait_timeout(guard, Duration::from_secs(30))
                    .map_err(|_| "the FCM token cache is unavailable".to_string())?;
                guard = next;
                if guard.refreshing && guard.cached.is_none() {
                    return Err("the FCM token fetch timed out".to_string());
                }
                continue;
            }
            guard.refreshing = true;
            drop(guard);
            let result = self.fetch_token();
            let mut guard = self
                .state
                .lock()
                .map_err(|_| "the FCM token cache is unavailable".to_string())?;
            if let Ok((token, expires_at)) = &result {
                guard.cached = Some(CachedToken {
                    token: token.clone(),
                    expires_at: *expires_at,
                });
            }
            guard.refreshing = false;
            self.wake.notify_all();
            return result.map(|(token, _)| token);
        }
    }

    fn invalidate(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.cached = None;
        }
    }

    fn fetch_token(&self) -> Result<(String, Instant), String> {
        let account = parse_service_account(&self.config.service_account)?;
        let assertion = self.assertion(&account)?;
        let body = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let request = HttpRequest {
            method: "POST".to_string(),
            url: self.config.token_uri.clone(),
            headers: vec![(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )],
            body: body.into_bytes(),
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
        let issued_at = now_epoch_seconds();
        let header = json!({"alg": "RS256", "typ": "JWT"});
        let claims = json!({
            "iss": account.client_email,
            "scope": SCOPE,
            "aud": self.config.token_uri,
            "iat": issued_at,
            "exp": issued_at + 3600,
        });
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
