//! TikTok Content Posting API v2 adapter: creator_info preflight, Inbox
//! (`drafted_in_app`) default and audited Direct Post, chunked FILE_UPLOAD,
//! photo carousel URL pull, async status polling and atomic refresh rotation.

use std::fs;

use crate::json::Json;
use crate::provider::HttpTransport;
mod carousel;
mod options;
mod status;

use carousel::publish_carousel;
use options::direct_post_info;
use status::{UNAUDITED_CODE, check_tiktok_error, fetch_status, response_error};

use crate::studio::platform::Platform;
use crate::studio::util::resolve_workspace_path;

use super::http_util::{
    adapter_error, apply_retry_after, bearer_headers, form_post, json_post, json_string,
    request_with_headers,
};
use super::{
    PublishError, PublishErrorKind, PublishReceipt, PublishRequest, PublisherAccount,
    ReceiptStatus, SocialPublisher, TokenBundle,
};

const INIT_INBOX: &str = "https://open.tiktokapis.com/v2/post/publish/inbox/video/init/";
const INIT_DIRECT: &str = "https://open.tiktokapis.com/v2/post/publish/video/init/";
const CREATOR_INFO_URL: &str = "https://open.tiktokapis.com/v2/post/publish/creator_info/query/";
const TOKEN_URL: &str = "https://open.tiktokapis.com/v2/oauth/token/";
const REVOKE_URL: &str = "https://open.tiktokapis.com/v2/oauth/revoke/";
const MB: u64 = 1024 * 1024;
const MAX_CHUNK: u64 = 64 * MB;
const MIN_CHUNK: u64 = 5 * MB;

pub struct TikTokPublisher;

impl SocialPublisher for TikTokPublisher {
    fn id(&self) -> &'static str {
        "tiktok"
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError> {
        let account = request.account.ok_or_else(|| {
            PublishError::auth(
                "account_required",
                "TikTok publish needs a connected account",
            )
        })?;
        let token = access_token(account)?;
        let access = token.access_token()?;
        preflight_creator_info(access, transport)?;
        if request.platform == Platform::TikTokCarousel {
            return publish_carousel(access, request, transport);
        }
        let video = load_video(request)?;
        let mode = if request.publish_mode == "inbox" {
            "inbox"
        } else {
            "direct"
        };
        let (init, inbox_fallback) =
            init_with_fallback(access, mode, request, video.len(), transport)?;
        if init.upload_url.is_empty() {
            return Err(PublishError::invalid(
                "upload_url_missing",
                "TikTok init reply has no upload_url",
            ));
        }
        upload_video(transport, &init.upload_url, access, &video)?;
        let synthetic = crate::studio::provenance::is_synthetic_request(request);
        let delivered_mode = if inbox_fallback { "inbox" } else { mode };
        finish_video(
            access,
            &init.publish_id,
            delivered_mode,
            synthetic,
            inbox_fallback,
            transport,
        )
    }

    fn poll_status(
        &self,
        publish_id: &str,
        account: Option<&PublisherAccount>,
        transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError> {
        let access = account_token(account)?.access_token()?;
        fetch_status(access, publish_id, transport)
    }

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError> {
        let refresh = token.refresh_token()?;
        let client_key = token.client_id.as_deref().unwrap_or("");
        let client_secret = token.client_secret.as_deref().unwrap_or("");
        if client_key.is_empty() || client_secret.is_empty() {
            return Err(PublishError::auth(
                "client_credentials_missing",
                "TikTok refresh needs client_id (client_key) and client_secret",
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
                ("client_key", client_key),
                ("client_secret", client_secret),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
            ],
        )?;
        if status != 200 {
            return Err(adapter_error("tiktok", status, &body.to_string()));
        }
        let mut next = token.clone();
        next.access_token = body
            .get("access_token")
            .and_then(Json::as_str)
            .ok_or_else(|| {
                PublishError::auth("refresh_failed", "no access_token in refresh reply")
            })?
            .to_string();
        let rotated = body
            .get("refresh_token")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                PublishError::auth(
                    "refresh_rotation_missing",
                    "TikTok refresh did not rotate the refresh token; reconnect the account",
                )
            })?;
        next.refresh_token = Some(rotated.to_string());
        next.expires_in = body.get("expires_in").and_then(Json::as_u64);
        next.refresh_expires_in = body.get("refresh_expires_in").and_then(Json::as_u64);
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
        let (status, body) = form_post(
            transport,
            REVOKE_URL,
            headers,
            &[
                ("client_key", token.client_id.as_deref().unwrap_or("")),
                (
                    "client_secret",
                    token.client_secret.as_deref().unwrap_or(""),
                ),
                ("token", access),
            ],
        )?;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(adapter_error("tiktok", status, &body.to_string()))
        }
    }
}

fn access_token(account: &PublisherAccount) -> Result<&TokenBundle, PublishError> {
    account
        .token
        .as_ref()
        .ok_or_else(|| PublishError::auth("token_missing", "TikTok account has no stored token"))
}

fn account_token(account: Option<&PublisherAccount>) -> Result<&TokenBundle, PublishError> {
    account
        .and_then(|account| account.token.as_ref())
        .ok_or_else(|| PublishError::auth("token_missing", "TikTok account has no stored token"))
}

fn preflight_creator_info(
    access: &str,
    transport: &dyn HttpTransport,
) -> Result<Json, PublishError> {
    let (status, reply) = json_post(
        transport,
        CREATOR_INFO_URL,
        bearer_headers(access, vec![("Content-Type", "application/json")]),
        &Json::object(vec![]),
    )?;
    if status != 200 {
        return Err(adapter_error("tiktok", status, &reply.to_string()));
    }
    check_tiktok_error(&reply)?;
    Ok(reply)
}

fn load_video(request: &PublishRequest<'_>) -> Result<Vec<u8>, PublishError> {
    let media = request.media.ok_or_else(|| {
        PublishError::invalid("media_required", "TikTok video publishing needs media")
    })?;
    let path = media.get("path").and_then(Json::as_str).unwrap_or("");
    let resolved = resolve_workspace_path(request.workspace, path, "TikTok media")
        .map_err(|(_, code, message)| PublishError::invalid(&code, message))?;
    fs::read(&resolved).map_err(|error| {
        PublishError::new(
            PublishErrorKind::Transient,
            "media_read_failed",
            format!("cannot read media for upload: {error}"),
        )
    })
}

struct VideoInit {
    publish_id: String,
    upload_url: String,
}

/// Start a Direct Post; if TikTok rejects it because this app is not audited,
/// fall back to an Inbox Draft without re-uploading or retrying in a loop.
fn init_with_fallback(
    access: &str,
    mode: &str,
    request: &PublishRequest<'_>,
    video_size: usize,
    transport: &dyn HttpTransport,
) -> Result<(VideoInit, bool), PublishError> {
    match init_video(access, mode, request, video_size, transport) {
        Ok(init) => Ok((init, false)),
        Err(error) if mode == "direct" && error.code == UNAUDITED_CODE => {
            let init = init_video(access, "inbox", request, video_size, transport)?;
            Ok((init, true))
        }
        Err(error) => Err(error),
    }
}

fn init_video(
    access: &str,
    mode: &str,
    request: &PublishRequest<'_>,
    video_size: usize,
    transport: &dyn HttpTransport,
) -> Result<VideoInit, PublishError> {
    let total = u64::try_from(video_size)
        .map_err(|_| PublishError::invalid("video_too_large", "video is too large to upload"))?;
    if total == 0 {
        return Err(PublishError::invalid(
            "empty_media",
            "cannot upload an empty video",
        ));
    }
    let chunk_size = if total <= MIN_CHUNK {
        total
    } else {
        (10 * MB).min(MAX_CHUNK)
    };
    let chunks = total.div_ceil(chunk_size);
    let source = Json::object(vec![
        ("source", Json::string("FILE_UPLOAD")),
        ("video_size", Json::from(total)),
        ("chunk_size", Json::from(chunk_size)),
        ("total_chunk_count", Json::from(chunks)),
    ]);
    let mut body = vec![("source_info", source)];
    let url = if mode == "inbox" {
        INIT_INBOX
    } else {
        body.push(("post_info", direct_post_info(request)?));
        INIT_DIRECT
    };
    let (status, reply) = json_post(
        transport,
        url,
        bearer_headers(access, vec![("Content-Type", "application/json")]),
        &Json::object(body),
    )?;
    if status != 200 {
        return Err(response_error(status, &reply));
    }
    check_tiktok_error(&reply)?;
    Ok(VideoInit {
        publish_id: json_string(&reply, &["data", "publish_id"]).unwrap_or_default(),
        upload_url: json_string(&reply, &["data", "upload_url"]).unwrap_or_default(),
    })
}

fn upload_video(
    transport: &dyn HttpTransport,
    upload_url: &str,
    access: &str,
    bytes: &[u8],
) -> Result<(), PublishError> {
    let total = bytes.len();
    let chunk_size = if total as u64 <= MIN_CHUNK {
        total
    } else {
        (10 * MB) as usize
    };
    let mut offset = 0usize;
    while offset < total {
        let end = (offset + chunk_size).min(total);
        let range = format!("bytes {offset}-{}/{total}", end - 1);
        let headers = bearer_headers(
            access,
            vec![
                ("Content-Type", "video/mp4"),
                ("Content-Range", range.as_str()),
            ],
        );
        let (status, response_headers, body) = request_with_headers(
            transport,
            "PUT",
            upload_url,
            headers,
            bytes[offset..end].to_vec(),
        )?;
        if !matches!(status, 200 | 201 | 206) {
            let mut error = adapter_error("tiktok", status, &body);
            apply_retry_after(&mut error, &response_headers);
            return Err(error);
        }
        offset = end;
    }
    Ok(())
}

fn finish_video(
    access: &str,
    publish_id: &str,
    mode: &str,
    synthetic: bool,
    inbox_fallback: bool,
    transport: &dyn HttpTransport,
) -> Result<PublishReceipt, PublishError> {
    if mode == "inbox" {
        let handoff = if inbox_fallback {
            "TikTok rejected Direct Post because this app is not audited; the video is in your Inbox Draft. Open TikTok on your phone to finish the draft"
        } else if synthetic {
            "open TikTok on your phone, enable the AI-generated content disclosure, and finish the draft"
        } else {
            "open TikTok on your phone to finish the draft"
        };
        let mut meta = vec![
            ("drafted_in_app", Json::from(true)),
            ("handoff", Json::string(handoff)),
        ];
        if inbox_fallback {
            meta.push(("direct_post", Json::Null));
            meta.push((
                "direct_post_fallback",
                Json::string("unaudited_app_inbox_draft"),
            ));
        }
        if synthetic {
            meta.push(("altered_or_synthetic_content", Json::from(true)));
        }
        return Ok(PublishReceipt {
            publish_id: publish_id.to_string(),
            post_url: None,
            status: ReceiptStatus::DraftedInApp,
            metadata: Json::object(meta),
        });
    }
    let status = fetch_status(access, publish_id, transport)?;
    let mut meta = vec![
        ("direct_post", Json::from(true)),
        (
            "provider_status",
            status.get("provider_status").cloned().unwrap_or(Json::Null),
        ),
    ];
    if synthetic {
        meta.push(("is_aigc", Json::from(true)));
    }
    Ok(PublishReceipt {
        publish_id: publish_id.to_string(),
        post_url: None,
        status: ReceiptStatus::Published,
        metadata: Json::object(meta),
    })
}
