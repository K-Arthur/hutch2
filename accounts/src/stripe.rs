//! Stripe test-mode integration: hosted checkout sessions and webhook signature
//! verification. Live keys are refused; card data never enters Hutch code.

use hmac::{Hmac, Mac};
use sha2::Sha256;

use serde_json::Value;

use crate::client::{OutRequest, send};
use crate::plans::Plan;

type HmacSha256 = Hmac<Sha256>;

pub const WEBHOOK_TOLERANCE_SECONDS: u64 = 300;

#[derive(Clone, Debug)]
pub struct StripeConfig {
    pub api_base: String,
    pub secret_key: String,
    pub webhook_secret: String,
}

impl StripeConfig {
    pub fn new(
        api_base: String,
        secret_key: String,
        webhook_secret: String,
    ) -> Result<Self, String> {
        if !secret_key.starts_with("sk_test_") && !secret_key.starts_with("rk_test_") {
            return Err(
                "live Stripe keys are refused in this slice; use a Stripe test-mode key"
                    .to_string(),
            );
        }
        if webhook_secret.is_empty() {
            return Err("the Stripe webhook secret is required".to_string());
        }
        Ok(Self {
            api_base: api_base.trim_end_matches('/').to_string(),
            secret_key,
            webhook_secret,
        })
    }

    pub fn create_checkout_session(
        &self,
        account_id: &str,
        email: &str,
        plan: &Plan,
        amount_cents: u64,
        success_url: &str,
        cancel_url: &str,
    ) -> Result<CheckoutSession, String> {
        let fields = checkout_fields(
            account_id,
            email,
            plan,
            amount_cents,
            success_url,
            cancel_url,
        );
        let body = form_encode(&fields);
        let response = send(&OutRequest {
            method: "POST".to_string(),
            url: format!("{}/v1/checkout/sessions", self.api_base),
            headers: vec![
                (
                    "Authorization".to_string(),
                    format!("Bearer {}", self.secret_key),
                ),
                (
                    "Content-Type".to_string(),
                    "application/x-www-form-urlencoded".to_string(),
                ),
                ("Stripe-Version".to_string(), "2026-01-01".to_string()),
            ],
            body: body.into_bytes(),
        })
        .map_err(|message| format!("the Stripe checkout request failed: {message}"))?;
        parse_checkout_response(response.status, &response.body)
    }

    pub fn fetch_subscription_period_end(&self, subscription_id: &str) -> Option<u64> {
        let response = send(&OutRequest {
            method: "GET".to_string(),
            url: format!("{}/v1/subscriptions/{subscription_id}", self.api_base),
            headers: vec![(
                "Authorization".to_string(),
                format!("Bearer {}", self.secret_key),
            )],
            body: Vec::new(),
        })
        .ok()?;
        if response.status != 200 {
            return None;
        }
        let value: Value = serde_json::from_slice(&response.body).ok()?;
        value.get("current_period_end").and_then(Value::as_u64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutSession {
    pub id: String,
    pub url: String,
}

fn checkout_fields(
    account_id: &str,
    email: &str,
    plan: &Plan,
    amount_cents: u64,
    success_url: &str,
    cancel_url: &str,
) -> Vec<(String, String)> {
    let mode = if plan.interval == "one_time" {
        "payment"
    } else {
        "subscription"
    };
    let mut fields = vec![
        ("mode".to_string(), mode.to_string()),
        ("line_items[0][quantity]".to_string(), "1".to_string()),
        (
            "line_items[0][price_data][currency]".to_string(),
            "usd".to_string(),
        ),
        (
            "line_items[0][price_data][unit_amount]".to_string(),
            amount_cents.to_string(),
        ),
        (
            "line_items[0][price_data][product_data][name]".to_string(),
            plan.name.to_string(),
        ),
        ("client_reference_id".to_string(), account_id.to_string()),
        ("customer_email".to_string(), email.to_string()),
        ("metadata[account_id]".to_string(), account_id.to_string()),
        ("metadata[plan]".to_string(), plan.id.to_string()),
        ("success_url".to_string(), success_url.to_string()),
        ("cancel_url".to_string(), cancel_url.to_string()),
    ];
    if plan.interval != "one_time" {
        fields.push((
            "line_items[0][price_data][recurring][interval]".to_string(),
            plan.interval.to_string(),
        ));
    }
    fields
}

fn parse_checkout_response(status: u16, body: &[u8]) -> Result<CheckoutSession, String> {
    if status != 200 {
        return Err(format!("Stripe refused checkout with HTTP {status}"));
    }
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| "the Stripe checkout response is not JSON".to_string())?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "the Stripe checkout response has no session id".to_string())?;
    let url = value
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        .ok_or_else(|| "the Stripe checkout response has no hosted URL".to_string())?;
    Ok(CheckoutSession {
        id: id.to_string(),
        url: url.to_string(),
    })
}

/// Verify `Stripe-Signature: t=<unix>,v1=<hex>` over `timestamp.payload`.
pub fn verify_webhook_signature(
    secret: &str,
    header: &str,
    payload: &[u8],
    now: u64,
) -> Result<(), String> {
    let mut timestamp = None;
    let mut signatures = Vec::new();
    for part in header.split(',') {
        let Some((key, value)) = part.trim().split_once('=') else {
            continue;
        };
        if key == "t" {
            timestamp = value.parse::<u64>().ok();
        } else if key == "v1" {
            signatures.push(value.to_string());
        }
    }
    let timestamp = timestamp.ok_or_else(|| "the Stripe signature has no timestamp".to_string())?;
    if signatures.is_empty() {
        return Err("the Stripe signature has no v1 digest".to_string());
    }
    let age = now.abs_diff(timestamp);
    if age > WEBHOOK_TOLERANCE_SECONDS {
        return Err("the Stripe signature timestamp is outside the tolerance".to_string());
    }
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|_| "the webhook secret is invalid".to_string())?;
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();
    let ok = signatures.iter().any(|candidate| {
        hex_decode(candidate)
            .map(|bytes| constant_time_eq(&bytes, &expected))
            .unwrap_or(false)
    });
    if ok {
        Ok(())
    } else {
        Err("the Stripe webhook signature did not verify".to_string())
    }
}

pub fn sign_webhook(secret: &str, timestamp: u64, payload: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("webhook secret");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let digest = mac.finalize().into_bytes();
    format!("t={timestamp},v1={}", hex_encode(&digest))
}

fn form_encode(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", url_encode(name), url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn url_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                match hex.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok())
        .collect()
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
