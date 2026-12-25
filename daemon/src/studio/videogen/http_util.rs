//! Shared HTTP, SSRF, Retry-After, redaction and atomic download helpers for
//! generative video adapters.

use std::fs;
use std::path::Path;

use crate::json::{self, Json};
use crate::provider::{BinaryHttpRequest, HttpRequest, HttpTransport};
use crate::sha256::sha256_hex;

use super::types::{GeneratedAsset, VideoGenError, VideoGenErrorKind};

pub(super) fn bearer_headers(
    api_key: Option<&str>,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut headers = Vec::with_capacity(extra.len() + 1);
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    for (name, value) in extra {
        headers.push(((*name).to_string(), (*value).to_string()));
    }
    headers
}

pub(super) fn redact(text: &str, api_key: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        out = out.replace(key, "<redacted>");
    }
    out
}

pub(super) type JsonHttpReply = (u16, Vec<(String, String)>, Json);

pub(super) fn json_request(
    transport: &dyn HttpTransport,
    method: &str,
    url: &str,
    api_key: Option<&str>,
    body: Option<&Json>,
) -> Result<JsonHttpReply, VideoGenError> {
    let payload = body
        .map(|value| value.to_string().into_bytes())
        .unwrap_or_default();
    let headers = if body.is_some() {
        bearer_headers(api_key, &[("Content-Type", "application/json")])
    } else {
        bearer_headers(api_key, &[])
    };
    let req = BinaryHttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body: payload,
    };
    let (response, response_headers) = transport.send_bytes_with_headers(&req).map_err(|err| {
        VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_transport_error",
            redact(&err, api_key),
        )
    })?;
    let parsed = json::parse(&response.body).unwrap_or(Json::Null);
    Ok((response.status, response_headers, parsed))
}

pub(super) fn delete_request(
    transport: &dyn HttpTransport,
    url: &str,
    api_key: Option<&str>,
) -> Result<u16, VideoGenError> {
    let response = transport
        .send(&HttpRequest {
            method: "DELETE".to_string(),
            url: url.to_string(),
            headers: bearer_headers(api_key, &[]),
            body: None,
        })
        .map_err(|err| {
            VideoGenError::new(
                VideoGenErrorKind::Transient,
                "videogen_cancel_failed",
                redact(&err, api_key),
            )
        })?;
    Ok(response.status)
}

pub(super) fn parse_retry_after_seconds(headers: &[(String, String)]) -> Option<u64> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .and_then(|(_, value)| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
}

pub(super) fn map_http_error(
    provider: &str,
    status: u16,
    headers: &[(String, String)],
    body: &Json,
    api_key: Option<&str>,
) -> VideoGenError {
    let detail = body
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(Json::as_str)
        .or_else(|| body.get("message").and_then(Json::as_str))
        .unwrap_or("provider rejected request");
    let safe = redact(detail, api_key);
    let trimmed: String = safe.chars().take(240).collect();
    match status {
        429 => VideoGenError::new(
            VideoGenErrorKind::RateLimited {
                retry_after_s: parse_retry_after_seconds(headers),
            },
            "videogen_rate_limited",
            format!("{provider} rate limited request: {trimmed}"),
        ),
        401 | 403 => VideoGenError::new(
            VideoGenErrorKind::AuthRequired,
            "videogen_auth_failed",
            format!("{provider} rejected credentials ({status})"),
        ),
        400 | 422 => VideoGenError::new(
            VideoGenErrorKind::InvalidRequest,
            "videogen_bad_request",
            format!("{provider} rejected parameters: {trimmed}"),
        ),
        408 | 500..=599 => VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_provider_error",
            format!("{provider} temporary error ({status}): {trimmed}"),
        ),
        _ => VideoGenError::new(
            VideoGenErrorKind::Permanent,
            "videogen_provider_error",
            format!("{provider} error ({status}): {trimmed}"),
        ),
    }
}

pub(super) fn extract_host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = if let Some(inner) = host_port.strip_prefix('[') {
        inner.split(']').next()?
    } else {
        host_port.split(':').next()?
    };
    let lower = host.to_ascii_lowercase();
    (!lower.is_empty()).then_some(lower)
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

pub(super) fn is_private_host(host: &str) -> bool {
    if is_loopback_host(host) || host == "0.0.0.0" {
        return true;
    }
    host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || (host.starts_with("172.")
            && host
                .split('.')
                .nth(1)
                .and_then(|part| part.parse::<u8>().ok())
                .is_some_and(|second| (16..=31).contains(&second)))
}

pub(super) fn validate_download_url(
    url: &str,
    allowed_hosts: &[String],
    allow_loopback_http: bool,
) -> Result<(), VideoGenError> {
    let lower = url.to_ascii_lowercase();
    let is_https = lower.starts_with("https://");
    let is_http = lower.starts_with("http://");
    let host = extract_host(url).ok_or_else(|| {
        VideoGenError::new(
            VideoGenErrorKind::SsrfBlocked,
            "videogen_invalid_url",
            "download URL has no valid host",
        )
    })?;
    if !(is_https || is_http && allow_loopback_http && is_loopback_host(&host)) {
        return Err(VideoGenError::new(
            VideoGenErrorKind::SsrfBlocked,
            "videogen_insecure_url",
            "download URL must use HTTPS (or loopback HTTP for local/test adapters)",
        ));
    }
    if !allow_loopback_http && is_private_host(&host) {
        return Err(VideoGenError::new(
            VideoGenErrorKind::SsrfBlocked,
            "videogen_ssrf_blocked",
            format!("download host {host} is a private address"),
        ));
    }
    let allowed = allowed_hosts
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case(&host));
    if !allowed {
        return Err(VideoGenError::new(
            VideoGenErrorKind::SsrfBlocked,
            "videogen_host_not_allowed",
            format!("download host {host} is not allowlisted for this adapter"),
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn download_to_path(
    url: &str,
    dest: &Path,
    api_key: Option<&str>,
    allowed_hosts: &[String],
    allow_loopback_http: bool,
    max_bytes: u64,
    expected_sha256: Option<&str>,
    transport: &dyn HttpTransport,
) -> Result<GeneratedAsset, VideoGenError> {
    validate_download_url(url, allowed_hosts, allow_loopback_http)?;
    let req = BinaryHttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: bearer_headers(api_key, &[]),
        body: Vec::new(),
    };
    let (status, headers, bytes) = transport.fetch_bytes(&req).map_err(|err| {
        VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_download_failed",
            redact(&err, api_key),
        )
    })?;
    if !(200..300).contains(&status) {
        return Err(map_http_error(
            "download",
            status,
            &headers,
            &Json::Null,
            api_key,
        ));
    }
    let digest = verify_downloaded_bytes(&bytes, max_bytes, expected_sha256)?;
    write_atomic_bytes(dest, &bytes)?;
    Ok(GeneratedAsset {
        path: dest.to_string_lossy().to_string(),
        sha256: digest,
        bytes: bytes.len() as u64,
    })
}

fn verify_downloaded_bytes(
    bytes: &[u8],
    max_bytes: u64,
    expected_sha256: Option<&str>,
) -> Result<String, VideoGenError> {
    if bytes.is_empty() {
        return Err(VideoGenError::new(
            VideoGenErrorKind::Permanent,
            "videogen_empty_download",
            "downloaded video is empty",
        ));
    }
    if bytes.len() as u64 > max_bytes {
        return Err(VideoGenError::new(
            VideoGenErrorKind::Permanent,
            "videogen_download_too_large",
            format!("downloaded video exceeds max size ({max_bytes} bytes)"),
        ));
    }
    let digest = sha256_hex(bytes);
    if let Some(expected) = expected_sha256
        && !expected.is_empty()
        && !digest.eq_ignore_ascii_case(expected.trim_start_matches("sha256:"))
    {
        return Err(VideoGenError::new(
            VideoGenErrorKind::Permanent,
            "videogen_checksum_mismatch",
            "downloaded video SHA-256 does not match provider digest",
        ));
    }
    Ok(digest)
}

fn write_atomic_bytes(dest: &Path, bytes: &[u8]) -> Result<(), VideoGenError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            VideoGenError::new(
                VideoGenErrorKind::Transient,
                "videogen_write_failed",
                format!("cannot create destination directory: {err}"),
            )
        })?;
    }
    let tmp = dest.with_extension("part");
    fs::write(&tmp, bytes).map_err(|err| {
        VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_write_failed",
            format!("cannot write temporary video: {err}"),
        )
    })?;
    fs::rename(&tmp, dest).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_write_failed",
            format!("cannot finalize video file: {err}"),
        )
    })
}
