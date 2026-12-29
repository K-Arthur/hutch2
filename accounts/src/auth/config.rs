//! Authentication configuration and origin rules for the accounts service.
//!
//! Deployment hardening is explicit: a public origin is configured by the
//! operator, cookies are `Secure` only when TLS is terminated in front of the
//! service, and forwarded headers are never trusted as identity. The
//! `trusted_proxy` flag documents that a proxy fronts the service and enables
//! client-address rate-limit keys; it never enables forwarded identity.

use crate::error::ApiError;
use crate::http::Request;

#[derive(Clone, Debug, Default)]
pub struct AuthConfig {
    pub public_origin: Option<String>,
    pub secure_cookies: bool,
    pub require_email_verification: bool,
    pub mail_command: Option<Vec<String>>,
    pub trusted_proxy: bool,
}

impl AuthConfig {
    pub fn new(
        public_origin: Option<String>,
        secure_cookies: bool,
        require_email_verification: bool,
        mail_command: Option<Vec<String>>,
        trusted_proxy: bool,
    ) -> Result<Self, String> {
        let public_origin = match public_origin {
            Some(raw) => Some(validate_origin(&raw, secure_cookies)?),
            None => None,
        };
        if trusted_proxy && public_origin.is_none() {
            return Err(
                "trusted_proxy requires public_origin; forwarded headers are never trusted without it"
                    .to_string(),
            );
        }
        if let Some(argv) = &mail_command {
            let invalid = argv.is_empty()
                || argv
                    .iter()
                    .any(|part| part.is_empty() || part.contains('\0'));
            if invalid {
                return Err(
                    "mail_command must be a non-empty argv list of non-empty strings".to_string(),
                );
            }
        }
        Ok(Self {
            public_origin,
            secure_cookies,
            require_email_verification,
            mail_command,
            trusted_proxy,
        })
    }

    pub fn secure_cookie(&self) -> bool {
        self.secure_cookies
            || self
                .public_origin
                .as_deref()
                .is_some_and(|origin| origin.starts_with("https://"))
    }

    pub fn mail_configured(&self) -> bool {
        self.mail_command
            .as_ref()
            .is_some_and(|argv| !argv.is_empty())
    }

    /// Absolute URL used in verification and reset links. Without an
    /// operator-configured origin the request Host is only honored when it is
    /// a loopback address, so a forged Host header cannot poison email links.
    pub fn link_url(&self, request: &Request, path: &str) -> String {
        match &self.public_origin {
            Some(origin) => format!("{origin}{path}"),
            None => {
                let host = request.header("host").unwrap_or("127.0.0.1");
                if host_is_loopback(host) {
                    format!("http://{host}{path}")
                } else {
                    format!("http://127.0.0.1{path}")
                }
            }
        }
    }

    /// Reject a cross-origin browser request. When `Origin` is present it must
    /// match the configured public origin (or the request host for local dev).
    /// `Referer` is checked when `Origin` is absent. Non-browser clients that
    /// send neither still need a valid CSRF token for cookie-auth mutations.
    pub fn check_origin(&self, request: &Request) -> Result<(), ApiError> {
        if let Some(origin) = request.header("origin") {
            return match self.allowed_origin(request, origin) {
                true => Ok(()),
                false => Err(origin_mismatch()),
            };
        }
        if let Some(referer) = request.header("referer") {
            let origin = origin_of(referer).unwrap_or("");
            return match self.allowed_origin(request, origin) {
                true => Ok(()),
                false => Err(origin_mismatch()),
            };
        }
        Ok(())
    }

    fn allowed_origin(&self, request: &Request, candidate: &str) -> bool {
        let candidate = normalize_origin(candidate);
        match &self.public_origin {
            Some(origin) => candidate.as_deref() == Some(origin.as_str()),
            None => {
                let host = request.header("host").unwrap_or("127.0.0.1");
                candidate.as_deref() == Some(format!("http://{host}").as_str())
            }
        }
    }
}

fn origin_mismatch() -> ApiError {
    ApiError::forbidden("origin_mismatch", "the request origin is not allowed")
}

fn host_is_loopback(host: &str) -> bool {
    let trimmed = host.trim();
    let hostname = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(hostname, "localhost" | "127.0.0.1" | "::1")
}

fn validate_origin(raw: &str, secure_cookies: bool) -> Result<String, String> {
    let origin = normalize_origin(raw).ok_or_else(|| {
        "public_origin must be an absolute http(s) origin with no path".to_string()
    })?;
    let is_https = origin.starts_with("https://");
    if !is_https {
        let authority = origin.trim_start_matches("http://");
        let local = authority.starts_with("localhost")
            || authority.starts_with("127.0.0.1")
            || authority.starts_with("[::1]");
        if !local {
            return Err(
                "public_origin must use https (http is only allowed for loopback)".to_string(),
            );
        }
        if secure_cookies {
            return Err("secure_cookies requires an https public_origin".to_string());
        }
    } else if !secure_cookies {
        return Err("an https public_origin requires secure_cookies = true".to_string());
    }
    Ok(origin)
}

fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, rest) = trimmed.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ', '\t']) {
        return None;
    }
    let host = rest.to_ascii_lowercase();
    if host.starts_with(':') || host.ends_with(':') {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

fn origin_of(url: &str) -> Option<&str> {
    let index = url.find("://")?;
    let rest = &url[index + 3..];
    let end = rest.find('/').unwrap_or(rest.len());
    Some(&url[..index + 3 + end])
}
