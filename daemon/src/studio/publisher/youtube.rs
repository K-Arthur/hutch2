//! YouTube Data API v3 adapter: resumable upload with 308 offset recovery,
//! `publishAt` native scheduling, status polling, refresh and revoke.
//! Stateless direct REST modelled on the ADR-approved `porjo/youtubeuploader`.

use std::fs;

mod extras;

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::studio::platform::Platform;
use crate::studio::util::resolve_workspace_path;

use extras::{category_id, load_thumbnail, set_thumbnail, tags, youtube_error};

use super::http_util::{
    adapter_error, apply_retry_after, bearer_headers, form_post, header_value, request_with_headers,
};
use super::{
    PublishError, PublishReceipt, PublishRequest, PublisherAccount, ReceiptStatus, SocialPublisher,
    TokenBundle,
};

const UPLOAD_URL: &str =
    "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status";
const API_URL: &str = "https://www.googleapis.com/youtube/v3/videos";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
const CHUNK_SIZE: usize = 8 * 1024 * 1024;

pub struct YouTubePublisher;

impl SocialPublisher for YouTubePublisher {
    fn id(&self) -> &'static str {
        "youtube"
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError> {
        let token = access_token(request)?;
        let media = request.media.ok_or_else(|| {
            PublishError::invalid("media_required", "YouTube publishing needs rendered media")
        })?;
        let path = media.get("path").and_then(Json::as_str).unwrap_or("");
        let resolved = resolve_workspace_path(request.workspace, path, "YouTube media")
            .map_err(|(_, code, message)| PublishError::invalid(&code, message))?;
        let bytes = fs::read(&resolved).map_err(|error| {
            PublishError::new(
                super::PublishErrorKind::Transient,
                "media_read_failed",
                format!("cannot read media for upload: {error}"),
            )
        })?;
        let thumbnail = load_thumbnail(request)?;
        let session = initiate_session(token, request, transport)?;
        let video_id = upload_chunks(transport, &session, token, &bytes)?;
        let thumbnail_outcome = thumbnail
            .as_ref()
            .map(|thumb| set_thumbnail(transport, token, &video_id, thumb));
        let post_url = match request.platform {
            Platform::YouTubeShort => format!("https://www.youtube.com/shorts/{video_id}"),
            _ => format!("https://www.youtube.com/watch?v={video_id}"),
        };
        Ok(PublishReceipt {
            publish_id: video_id,
            post_url: Some(post_url),
            status: ReceiptStatus::Published,
            metadata: receipt_metadata(thumbnail_outcome),
        })
    }

    fn poll_status(
        &self,
        publish_id: &str,
        account: Option<&PublisherAccount>,
        transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError> {
        let token = account_token(account)?;
        let url = format!("{API_URL}?id={publish_id}&part=status");
        let headers = bearer_headers(token, Vec::new());
        let response = transport
            .send(&crate::provider::HttpRequest {
                method: "GET".to_string(),
                url,
                headers,
                body: None,
            })
            .map_err(|error| {
                PublishError::new(
                    super::PublishErrorKind::Transient,
                    "transport_error",
                    format!("status request failed: {error}"),
                )
            })?;
        if response.status != 200 {
            return Err(adapter_error("youtube", response.status, &response.body));
        }
        let value = crate::json::parse(&response.body).unwrap_or(Json::Null);
        let status = value
            .get("items")
            .and_then(Json::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("status"))
            .cloned()
            .unwrap_or(Json::Null);
        Ok(Json::object(vec![
            ("publish_id", Json::string(publish_id)),
            ("status", Json::string("published")),
            ("provider_status", status),
        ]))
    }

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError> {
        let refresh = token.refresh_token()?;
        let client_id = token.client_id.as_deref().unwrap_or("");
        let client_secret = token.client_secret.as_deref().unwrap_or("");
        if client_id.is_empty() || client_secret.is_empty() {
            return Err(PublishError::auth(
                "client_credentials_missing",
                "YouTube refresh needs client_id and client_secret in the token bundle",
            ));
        }
        let headers = vec![(
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        )];
        let (status, body) = form_post(
            transport,
            TOKEN_URL,
            headers,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
                ("client_id", client_id),
                ("client_secret", client_secret),
            ],
        )?;
        if status != 200 {
            return Err(adapter_error("youtube", status, &body.to_string()));
        }
        let mut next = token.clone();
        next.access_token = body
            .get("access_token")
            .and_then(Json::as_str)
            .ok_or_else(|| {
                PublishError::auth("refresh_failed", "no access_token in refresh reply")
            })?
            .to_string();
        next.expires_in = body.get("expires_in").and_then(Json::as_u64);
        if let Some(rotated) = body.get("refresh_token").and_then(Json::as_str) {
            next.refresh_token = Some(rotated.to_string());
        }
        Ok(next)
    }

    fn revoke(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<(), PublishError> {
        let access = token.access_token()?;
        let headers = vec![(
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        )];
        let (status, body) = form_post(transport, REVOKE_URL, headers, &[("token", access)])?;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(adapter_error("youtube", status, &body.to_string()))
        }
    }
}

fn access_token<'a>(request: &'a PublishRequest<'_>) -> Result<&'a str, PublishError> {
    let account = request.account.ok_or_else(|| {
        PublishError::auth(
            "account_required",
            "YouTube publish needs a connected account",
        )
    })?;
    let token = account.token.as_ref().ok_or_else(|| {
        PublishError::auth("token_missing", "YouTube account has no stored token")
    })?;
    token.access_token()
}

fn account_token(account: Option<&PublisherAccount>) -> Result<&str, PublishError> {
    account
        .and_then(|account| account.token.as_ref())
        .ok_or_else(|| PublishError::auth("token_missing", "YouTube account has no stored token"))?
        .access_token()
}

fn initiate_session(
    token: &str,
    request: &PublishRequest<'_>,
    transport: &dyn HttpTransport,
) -> Result<String, PublishError> {
    let body = video_metadata(request);
    let headers = bearer_headers(
        token,
        vec![
            ("Content-Type", "application/json; charset=utf-8"),
            ("X-Upload-Content-Type", "video/mp4"),
        ],
    );
    let (status, response_headers, response_body) = request_with_headers(
        transport,
        "POST",
        UPLOAD_URL,
        headers,
        body.to_string().into_bytes(),
    )?;
    if status != 200 && status != 201 {
        let mut error = youtube_error(status, &response_body);
        apply_retry_after(&mut error, &response_headers);
        return Err(error);
    }
    header_value(&response_headers, "location")
        .map(str::to_string)
        .ok_or_else(|| {
            PublishError::new(
                super::PublishErrorKind::Permanent,
                "upload_session_missing",
                "YouTube resumable upload did not return a Location header",
            )
        })
}

fn video_metadata(request: &PublishRequest<'_>) -> Json {
    let copy = request.copy;
    let title = copy
        .get("title")
        .and_then(Json::as_str)
        .or_else(|| copy.get("description").and_then(Json::as_str))
        .unwrap_or("Untitled")
        .chars()
        .take(100)
        .collect::<String>();
    let description = copy
        .get("description")
        .and_then(Json::as_str)
        .or_else(|| copy.get("text").and_then(Json::as_str))
        .unwrap_or("")
        .to_string();
    let privacy_status = copy
        .get("privacy")
        .and_then(Json::as_str)
        .filter(|value| matches!(*value, "private" | "unlisted" | "public"))
        .unwrap_or("private");
    let mut status_fields = vec![("privacyStatus", Json::string(privacy_status))];
    if let Some(slot) = request.scheduled_for {
        status_fields = vec![
            ("privacyStatus", Json::string("private")),
            ("publishAt", Json::string(slot)),
        ];
    }
    if crate::studio::provenance::is_synthetic_request(request) {
        status_fields.push(("containsSyntheticMedia", Json::from(true)));
    }
    Json::object(vec![
        (
            "snippet",
            Json::object(vec![
                ("title", Json::string(title)),
                ("description", Json::string(description)),
                ("tags", Json::Array(tags(copy))),
                ("categoryId", Json::string(category_id(copy))),
            ]),
        ),
        ("status", Json::object(status_fields)),
    ])
}

fn receipt_metadata(thumbnail: Option<Json>) -> Json {
    let mut fields = vec![
        ("upload_status", Json::string("uploaded")),
        ("resumable_session", Json::from(true)),
    ];
    if let Some(outcome) = thumbnail {
        fields.push(("thumbnail", outcome));
    }
    Json::object(fields)
}

fn upload_chunks(
    transport: &dyn HttpTransport,
    session_url: &str,
    token: &str,
    bytes: &[u8],
) -> Result<String, PublishError> {
    if bytes.is_empty() {
        return Err(PublishError::invalid(
            "empty_media",
            "cannot upload an empty media file",
        ));
    }
    let total = bytes.len();
    let mut offset = 0usize;
    while offset < total {
        let end = (offset + CHUNK_SIZE).min(total);
        let range = format!("bytes {offset}-{}/{total}", end - 1);
        let headers = bearer_headers(
            token,
            vec![
                ("Content-Type", "video/mp4"),
                ("Content-Range", range.as_str()),
            ],
        );
        let (status, response_headers, body) = request_with_headers(
            transport,
            "PUT",
            session_url,
            headers,
            bytes[offset..end].to_vec(),
        )?;
        match status {
            200 | 201 => return video_id_from(&body),
            308 => {
                let next = next_offset(&response_headers, end);
                if next <= offset {
                    return Err(PublishError::new(
                        super::PublishErrorKind::Transient,
                        "upload_stalled",
                        "YouTube upload did not advance",
                    ));
                }
                offset = next;
            }
            _ => {
                let mut error = youtube_error(status, &body);
                apply_retry_after(&mut error, &response_headers);
                return Err(error);
            }
        }
    }
    Err(PublishError::new(
        super::PublishErrorKind::Transient,
        "upload_incomplete",
        "YouTube upload ended without a video id",
    ))
}

fn next_offset(headers: &[(String, String)], fallback: usize) -> usize {
    let Some(range) = header_value(headers, "range") else {
        return fallback;
    };
    let end = range
        .trim_start_matches("bytes=")
        .split('-')
        .nth(1)
        .and_then(|value| value.parse::<usize>().ok());
    end.map(|value| value.saturating_add(1)).unwrap_or(fallback)
}

fn video_id_from(body: &str) -> Result<String, PublishError> {
    let value = crate::json::parse(body).unwrap_or(Json::Null);
    value
        .get("id")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            PublishError::new(
                super::PublishErrorKind::Permanent,
                "upload_reply_invalid",
                "YouTube upload reply has no video id",
            )
        })
}
