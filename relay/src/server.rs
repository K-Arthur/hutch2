//! Relay routes: liveness, readiness, aggregate metrics, registration and the
//! capability push endpoint. No request path is ever logged.

use std::sync::Arc;

use serde::Deserialize;

use crate::client::HttpTransport;
use crate::config::RuntimeConfig;
use crate::http::{MAX_BODY_BYTES, Request, Response};
use crate::jwt::RsaSigner;
use crate::metrics::{Metrics, PushOutcome};
use crate::provider::{Providers, PushMeta, now_epoch_seconds};
use crate::ratelimit::RateLimiter;
use crate::seal::RoutingClaims;

const MAX_TTL_SECONDS: u64 = 2_419_200;
const MIN_RECORD_BYTES: usize = 102;

pub struct RelayState {
    config: RuntimeConfig,
    providers: Providers,
    metrics: Metrics,
    limiter: RateLimiter,
}

impl RelayState {
    pub fn new(
        config: RuntimeConfig,
        transport: Arc<dyn HttpTransport>,
        signer: Arc<dyn RsaSigner>,
    ) -> Result<Self, String> {
        let providers = Providers::build(&config, transport, signer)?;
        let limiter = RateLimiter::new(config.rate_limit_per_minute);
        Ok(Self {
            config,
            providers,
            metrics: Metrics::default(),
            limiter,
        })
    }

    pub fn handle(&self, request: &Request) -> Response {
        if request.method == "GET" && request.path == "/healthz" {
            return Response::text(200, "ok\n".to_string());
        }
        if request.method == "GET" && request.path == "/readyz" {
            let ready = self.providers.ready();
            return if ready {
                Response::text(200, "ready\n".to_string())
            } else {
                Response::text(503, "not ready\n".to_string())
            };
        }
        if request.method == "GET" && request.path == "/metrics" {
            return Response::text(200, self.metrics.render());
        }
        if request.path == "/v1/register" {
            return self.route_register(request);
        }
        if let Some(token) = request.path.strip_prefix("/v1/push/") {
            return self.route_push(request, token);
        }
        Response::empty(404)
    }

    fn route_register(&self, request: &Request) -> Response {
        if request.method != "POST" {
            return Response::empty(405);
        }
        if !self.registration_authorized(request) {
            return Response::empty(401);
        }
        let input: RegisterRequest = match serde_json::from_slice(&request.body) {
            Ok(value) => value,
            Err(_) => {
                self.metrics.record_invalid();
                return Response::empty(400);
            }
        };
        let claims = RoutingClaims {
            provider: input.provider,
            app: input.app,
            environment: input.environment,
            subscription_id: input.subscription_id,
            device_token: input.device_token,
            issued_at: now_epoch_seconds(),
        };
        if claims.validate().is_err() || !self.provider_matches(&claims) {
            self.metrics.record_invalid();
            return Response::empty(400);
        }
        let sealed = match self.config.sealer.seal(&claims) {
            Ok(token) => token,
            Err(_) => return Response::empty(503),
        };
        self.metrics.record_registration();
        let endpoint = format!("{}/v1/push/{sealed}", self.config.public_base_url);
        let body = serde_json::json!({
            "endpoint": endpoint,
            "key_id": self.config.sealer.active_key_id(),
            "issued_at": claims.issued_at,
        });
        Response::json(201, body.to_string())
    }

    fn route_push(&self, request: &Request, token: &str) -> Response {
        if request.method != "POST" {
            return Response::empty(405);
        }
        if token.is_empty() || token.contains('/') {
            return Response::empty(404);
        }
        if !self.limiter.allow(token) {
            self.metrics.record_rate_limited();
            return Response::empty(429);
        }
        let (claims, meta) = match self.open_push(request, token) {
            Ok(value) => value,
            Err(response) => return response,
        };
        self.push_outcome(self.providers.send(&claims, &request.body, &meta))
    }

    fn open_push(
        &self,
        request: &Request,
        token: &str,
    ) -> Result<(RoutingClaims, PushMeta), Response> {
        let claims = self.config.sealer.open(token).map_err(|_| {
            self.metrics.record_invalid();
            Response::empty(404)
        })?;
        let meta = parse_meta(request).map_err(|()| {
            self.metrics.record_invalid();
            Response::empty(400)
        })?;
        Ok((claims, meta))
    }

    fn push_outcome(&self, result: Result<PushOutcome, String>) -> Response {
        match result {
            Ok(PushOutcome::Ok) => {
                self.metrics.record_push(PushOutcome::Ok);
                Response::empty(201)
            }
            Ok(PushOutcome::Gone) => {
                self.metrics.record_push(PushOutcome::Gone);
                Response::empty(410)
            }
            Ok(PushOutcome::Failed) | Err(_) => {
                self.metrics.record_push(PushOutcome::Failed);
                Response::empty(502)
            }
        }
    }

    fn registration_authorized(&self, request: &Request) -> bool {
        let Some(expected) = &self.config.registration_token else {
            return true;
        };
        let Some(header) = request.header("authorization") else {
            return false;
        };
        let Some(provided) = header.strip_prefix("Bearer ") else {
            return false;
        };
        constant_time_eq(provided.as_bytes(), expected.as_bytes())
    }

    fn provider_matches(&self, claims: &RoutingClaims) -> bool {
        match claims.provider.as_str() {
            "fcm" => self.config.fcm.as_ref().is_some_and(|config| {
                config.app == claims.app && config.environment == claims.environment
            }),
            "apns" => self.config.apns.as_ref().is_some_and(|config| {
                config.app == claims.app && config.environment == claims.environment
            }),
            _ => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterRequest {
    provider: String,
    app: String,
    environment: String,
    subscription_id: String,
    device_token: String,
}

fn parse_meta(request: &Request) -> Result<PushMeta, ()> {
    if request.body.len() < MIN_RECORD_BYTES || request.body.len() > MAX_BODY_BYTES {
        return Err(());
    }
    let encoding = request.header("content-encoding").ok_or(())?;
    if !encoding.eq_ignore_ascii_case("aes128gcm") {
        return Err(());
    }
    let ttl_seconds = match request.header("ttl") {
        Some(value) => value.parse::<u64>().map_err(|_| ())?,
        None => crate::config::default_ttl_seconds(),
    };
    if ttl_seconds > MAX_TTL_SECONDS {
        return Err(());
    }
    let topic = match request.header("topic") {
        Some(value) => {
            if value.is_empty()
                || value.len() > 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                return Err(());
            }
            Some(value.to_string())
        }
        None => None,
    };
    if let Some(urgency) = request.header("urgency")
        && !matches!(urgency, "very-low" | "low" | "normal" | "high")
    {
        return Err(());
    }
    Ok(PushMeta { topic, ttl_seconds })
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}
