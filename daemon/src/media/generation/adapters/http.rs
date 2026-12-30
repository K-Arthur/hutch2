//! Shared HTTP, multipart, JSON extraction and safe download helpers for
//! media adapters.

use crate::json::{self, Json};
use crate::provider::http::BinaryHttpRequest;

use super::AdapterContext;
use crate::media::generation::error::{GenError, map_status, redact};

pub struct Multipart {
    boundary: String,
    body: Vec<u8>,
}

impl Multipart {
    pub fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        Self {
            boundary: format!("hutch-{nanos:x}-{}", std::process::id()),
            body: Vec::new(),
        }
    }

    pub fn field(mut self, name: &str, value: &str) -> Self {
        self.body
            .extend_from_slice(format!("--{}\r\n", self.boundary).as_bytes());
        self.body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        self.body.extend_from_slice(value.as_bytes());
        self.body.extend_from_slice(b"\r\n");
        self
    }

    pub fn file(mut self, name: &str, filename: &str, mime: &str, bytes: &[u8]) -> Self {
        self.body
            .extend_from_slice(format!("--{}\r\n", self.boundary).as_bytes());
        self.body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
            )
            .as_bytes(),
        );
        self.body.extend_from_slice(bytes);
        self.body.extend_from_slice(b"\r\n");
        self
    }

    pub fn finish(mut self) -> (String, Vec<u8>) {
        self.body
            .extend_from_slice(format!("--{}--\r\n", self.boundary).as_bytes());
        (
            format!("multipart/form-data; boundary={}", self.boundary),
            self.body,
        )
    }
}

pub fn bearer(key: &str) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if !key.is_empty() {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    headers
}

pub type JsonReply = (u16, Vec<(String, String)>, Json);
pub type BytesReply = (u16, Vec<(String, String)>, Vec<u8>);

pub fn json_request(
    ctx: &AdapterContext<'_>,
    method: &str,
    url: &str,
    mut headers: Vec<(String, String)>,
    body: Option<&Json>,
) -> Result<JsonReply, GenError> {
    if body.is_some()
        && !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    let payload = body
        .map(|value| value.to_string().into_bytes())
        .unwrap_or_default();
    let (status, response_headers, bytes) = raw_request(ctx, method, url, headers, payload)?;
    let parsed = json::parse(&String::from_utf8_lossy(&bytes)).ok();
    if !(200..300).contains(&status) {
        let detail = parsed
            .as_ref()
            .and_then(error_detail)
            .unwrap_or_else(|| String::from_utf8_lossy(&bytes).chars().take(200).collect());
        return Err(map_status(
            status,
            ctx.provider.display_name,
            &redact(&detail, &ctx.api_key),
            &response_headers,
        ));
    }
    let Some(parsed) = parsed else {
        return Err(GenError::new(
            502,
            "provider_invalid_response",
            format!("{} returned a non-JSON response", ctx.provider.display_name),
        ));
    };
    Ok((status, response_headers, parsed))
}

pub fn raw_request(
    ctx: &AdapterContext<'_>,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<BytesReply, GenError> {
    validate_url_for_provider(ctx, url)?;
    let request = BinaryHttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body,
    };
    ctx.transport
        .fetch_bytes(&request)
        .map_err(|error| network_error(ctx, &error))
}

fn network_error(ctx: &AdapterContext<'_>, error: &str) -> GenError {
    GenError {
        status: 502,
        code: "provider_network_error".to_string(),
        message: format!(
            "{} request failed: {}",
            ctx.provider.display_name,
            redact(error, &ctx.api_key)
        ),
        retryable: true,
        retry_after_s: None,
    }
}

pub fn download(
    ctx: &AdapterContext<'_>,
    url: &str,
    headers: Vec<(String, String)>,
) -> Result<Vec<u8>, GenError> {
    let (status, response_headers, bytes) = fetch_download(ctx, url, headers)?;
    if !(200..300).contains(&status) {
        return Err(map_status(
            status,
            ctx.provider.display_name,
            "download failed",
            &response_headers,
        ));
    }
    if bytes.is_empty() {
        return Err(GenError::new(
            502,
            "generation_output_empty",
            "provider returned an empty output",
        ));
    }
    Ok(bytes)
}

fn fetch_download(
    ctx: &AdapterContext<'_>,
    url: &str,
    headers: Vec<(String, String)>,
) -> Result<BytesReply, GenError> {
    validate_url_for_provider(ctx, url)?;
    let request = BinaryHttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers,
        body: Vec::new(),
    };
    let max_bytes = usize::try_from(ctx.max_download_bytes).unwrap_or(usize::MAX);
    match ctx.transport.fetch_bytes_limited(&request, max_bytes) {
        Ok(reply) => Ok(reply),
        Err(error) if error == "response_too_large" => Err(GenError::new(
            413,
            "generation_output_too_large",
            format!("downloaded output exceeds {} bytes", ctx.max_download_bytes),
        )),
        Err(error) => Err(network_error(ctx, &error)),
    }
}

fn validate_url_for_provider(ctx: &AdapterContext<'_>, url: &str) -> Result<(), GenError> {
    let loopback_allowed =
        ctx.provider.endpoint_policy != crate::media::providers::EndpointPolicyKind::Fixed;
    let lower = url.to_ascii_lowercase();
    let policy = if loopback_allowed && lower.starts_with("http://") {
        crate::provider::network::EndpointPolicy::Custom
    } else {
        crate::provider::network::EndpointPolicy::PublicHttps
    };
    crate::provider::network::resolve_request_endpoint(url, policy)
        .map(|_| ())
        .map_err(|error| {
            GenError::new(
                400,
                "unsafe_provider_url",
                format!("refusing provider URL: {error}"),
            )
        })
}

pub fn error_detail(value: &Json) -> Option<String> {
    let candidate = value
        .get("error")
        .and_then(|error| error.get("message").or(Some(error)))
        .or_else(|| value.get("message"))
        .or_else(|| value.get("detail"))
        .or_else(|| {
            value
                .get("base_resp")
                .and_then(|base| base.get("status_msg"))
        });
    match candidate {
        Some(Json::String(text)) => Some(text.clone()),
        Some(other) => Some(other.to_string()),
        None => None,
    }
}

/// Percent-encode one URL path segment.
pub fn encode_path_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Percent-encode one query parameter value.
pub fn encode_query(value: &str) -> String {
    encode_path_segment(value)
}

pub fn data_uri(input: &crate::media::generation::types::LocalInput) -> String {
    format!(
        "data:{};base64,{}",
        input.mime,
        crate::provider::image::encode_base64(&input.bytes)
    )
}

pub fn strip_data_uri(data: &str) -> &str {
    match data.split_once(',') {
        Some((head, payload)) if head.starts_with("data:") => payload,
        _ => data,
    }
}

pub fn decode_hex(text: &str) -> Result<Vec<u8>, GenError> {
    let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    if !compact.len().is_multiple_of(2) {
        return Err(GenError::new(
            502,
            "provider_invalid_response",
            "provider returned odd-length hex audio",
        ));
    }
    let mut out = Vec::with_capacity(compact.len() / 2);
    let bytes = compact.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let pair = std::str::from_utf8(&bytes[index..index + 2]).map_err(|_| {
            GenError::new(
                502,
                "provider_invalid_response",
                "provider returned invalid hex",
            )
        })?;
        let value = u8::from_str_radix(pair, 16).map_err(|_| {
            GenError::new(
                502,
                "provider_invalid_response",
                "provider returned invalid hex",
            )
        })?;
        out.push(value);
        index += 2;
    }
    Ok(out)
}

pub fn pcm_to_wav(pcm: &[u8], sample_rate: u32, channels: u16, bits: u16) -> Vec<u8> {
    let block_align = channels.saturating_mul(bits / 8);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));
    let data_len = pcm.len() as u32;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

/// Collect a streaming response body with a hard byte cap.
pub fn stream_request(
    ctx: &AdapterContext<'_>,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
) -> Result<Vec<u8>, GenError> {
    validate_url_for_provider(ctx, url)?;
    let request = crate::provider::http::HttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body: body.map(|bytes| String::from_utf8_lossy(&bytes).to_string()),
    };
    let cap = ctx.max_download_bytes as usize;
    let mut bytes = Vec::new();
    let mut overflow = false;
    let result = ctx.transport.send_stream(&request, &mut |status, chunk| {
        if status.is_some_and(|code| !(200..300).contains(&code)) {
            return;
        }
        if bytes.len().saturating_add(chunk.len()) > cap {
            overflow = true;
            return;
        }
        bytes.extend_from_slice(chunk);
    });
    let response = result.map_err(|error| GenError {
        status: 502,
        code: "provider_network_error".to_string(),
        message: format!(
            "{} stream failed: {}",
            ctx.provider.display_name,
            redact(&error, &ctx.api_key)
        ),
        retryable: true,
        retry_after_s: None,
    })?;
    finish_stream(ctx, response, bytes, overflow)
}

fn finish_stream(
    ctx: &AdapterContext<'_>,
    response: crate::provider::http::HttpResponse,
    mut bytes: Vec<u8>,
    overflow: bool,
) -> Result<Vec<u8>, GenError> {
    if !(200..300).contains(&response.status) {
        return Err(map_status(
            response.status,
            ctx.provider.display_name,
            "stream rejected",
            &[],
        ));
    }
    if overflow {
        return Err(GenError::new(
            413,
            "generation_output_too_large",
            format!("streamed output exceeds {} bytes", ctx.max_download_bytes),
        ));
    }
    if bytes.is_empty() {
        bits_fallback(&mut bytes, response);
    }
    if bytes.is_empty() {
        return Err(GenError::new(
            502,
            "generation_output_empty",
            "provider returned an empty stream",
        ));
    }
    Ok(bytes)
}

fn bits_fallback(bytes: &mut Vec<u8>, response: crate::provider::http::HttpResponse) {
    // Some transports only deliver via the returned string fallback.
    bytes.extend_from_slice(response.body.as_bytes());
}
