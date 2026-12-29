//! Shared provider HTTP calls over the daemon's existing HttpTransport, with
//! bounded bodies, redacted provider errors and rate-limit status mapping.

use crate::json::{self, Json};
use crate::provider::{BinaryHttpRequest, HttpTransport};

use super::super::types::{MailError, MailResult};

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> MailResult<Json> {
        json::parse(&self.body).map_err(|_| {
            MailError::new(
                502,
                "provider_bad_response",
                "the mail provider returned invalid JSON",
            )
        })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn send(
    transport: &dyn HttpTransport,
    method: &str,
    url: &str,
    bearer: Option<&str>,
    mut headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    provider: &str,
) -> MailResult<Reply> {
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") {
        return Err(MailError::new(
            502,
            "provider_url_refused",
            "a mail provider URL was not HTTPS",
        ));
    }
    if let Some(token) = bearer {
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    let request = BinaryHttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body: body.unwrap_or_default(),
    };
    let (response, response_headers) =
        transport
            .send_bytes_with_headers(&request)
            .map_err(|error| {
                MailError::provider(
                    "provider_unavailable",
                    format!("{provider} could not be reached: {error}"),
                )
            })?;
    Ok(Reply {
        status: response.status,
        headers: response_headers,
        body: response.body,
    })
}

pub fn json_body(body: Option<&Json>) -> Option<Vec<u8>> {
    body.map(|value| value.to_string().into_bytes())
}

/// Map a non-2xx provider reply to a stable problem code and redacted text.
pub fn error_from_reply(reply: &Reply, provider: &str) -> MailError {
    let detail = provider_detail(&reply.body);
    let message = format!("{provider} returned HTTP {}: {detail}", reply.status);
    match reply.status {
        401 => MailError::new(409, "auth_expired", message),
        403 => MailError::new(403, "permission_denied", message),
        404 => MailError::not_found("provider_not_found", message),
        429 => {
            let pause = reply
                .header("retry-after")
                .map(|value| format!(" (retry after {value})"))
                .unwrap_or_default();
            MailError::new(
                429,
                "rate_limited",
                format!(
                    "{provider} rate limited the request{postfix}",
                    postfix = pause
                ),
            )
            .retryable(true)
        }
        400..=499 => MailError::new(400, "provider_rejected", message),
        _ => MailError::provider("provider_unavailable", message),
    }
}

pub fn ensure_ok(reply: Reply, provider: &str) -> MailResult<Reply> {
    if (200..300).contains(&reply.status) {
        Ok(reply)
    } else {
        Err(error_from_reply(&reply, provider))
    }
}

/// Extract a short provider message without leaking whole response bodies.
pub fn provider_detail(body: &str) -> String {
    let parsed = json::parse(body).ok();
    let text = parsed.as_ref().and_then(|value| {
        let error = value.get("error");
        error
            .and_then(|item| item.get("message"))
            .and_then(Json::as_str)
            .or_else(|| error.and_then(Json::as_str))
            .or_else(|| value.get("error_description").and_then(Json::as_str))
            .or_else(|| value.get("message").and_then(Json::as_str))
    });
    let Some(raw) = text else {
        return format!("unexpected response ({} bytes)", body.len());
    };
    raw.replace(['\r', '\n'], " ").chars().take(240).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_errors_are_stable_and_redacted() {
        let reply = Reply {
            status: 429,
            headers: vec![("Retry-After".to_string(), "30".to_string())],
            body: r#"{"error":{"message":"slow down secret-ish"}}"#.to_string(),
        };
        let error = error_from_reply(&reply, "Gmail");
        assert_eq!(error.code, "rate_limited");
        assert!(error.retryable);
        assert!(error.message.contains("retry after 30"));
        let denied = Reply {
            status: 403,
            headers: Vec::new(),
            body: r#"{"error":{"message":"forbidden"}}"#.to_string(),
        };
        assert_eq!(error_from_reply(&denied, "Gmail").code, "permission_denied");
    }
}
