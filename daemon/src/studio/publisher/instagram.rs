//! Instagram Graph / Content Publishing API adapter: Reels and carousel
//! container create → poll → publish, refresh and permission revoke. Local
//! media needs a public HTTPS URL (or the Export Bundle fallback); the adapter
//! refuses private hosts and missing staging instead of silently failing.

use std::time::Duration;

use crate::json::Json;
use crate::provider::{HttpRequest, HttpTransport};
use crate::studio::platform::Platform;

mod carousel;
mod image;
mod reel;
use carousel::create_carousel_container;
use image::create_image_container;
use reel::create_reel_container;

use super::http_util::{adapter_error, bearer_headers, form_encode, form_post, json_string};
use super::{
    PublishError, PublishErrorKind, PublishReceipt, PublishRequest, PublisherAccount,
    ReceiptStatus, SocialPublisher, TokenBundle,
};

const GRAPH_BASE: &str = "https://graph.instagram.com/v26.0";
const REFRESH_URL: &str = "https://graph.instagram.com/refresh_access_token";
const POLL_ATTEMPTS: usize = 12;
const POLL_INTERVAL: Duration = if cfg!(test) {
    Duration::from_millis(1)
} else {
    Duration::from_secs(5)
};

pub struct InstagramPublisher;

impl SocialPublisher for InstagramPublisher {
    fn id(&self) -> &'static str {
        "instagram"
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError> {
        let account = request.account.ok_or_else(|| {
            PublishError::auth(
                "account_required",
                "Instagram publish needs a connected account",
            )
        })?;
        let token = access_token(account)?;
        let user_id = user_id(account, token)?;
        let container = match request.platform {
            Platform::InstagramCarousel => {
                create_carousel_container(token, &user_id, request, transport)?
            }
            Platform::InstagramImage => {
                create_image_container(token, &user_id, request, transport)?
            }
            _ => create_reel_container(token, &user_id, request, transport)?,
        };
        wait_finished(token.access_token()?, &container, transport)?;
        let published = publish_container(token, &user_id, &container, transport)?;
        let post_url = match request.platform {
            Platform::InstagramCarousel | Platform::InstagramImage => {
                format!("https://www.instagram.com/p/{published}/")
            }
            _ => format!("https://www.instagram.com/reel/{published}/"),
        };
        Ok(PublishReceipt {
            publish_id: published,
            post_url: Some(post_url),
            status: ReceiptStatus::Published,
            metadata: Json::object(vec![
                ("container_id", Json::string(container)),
                ("published", Json::from(true)),
            ]),
        })
    }

    fn poll_status(
        &self,
        publish_id: &str,
        account: Option<&PublisherAccount>,
        transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError> {
        let token = account_token(account)?;
        let url = format!("{GRAPH_BASE}/{publish_id}?fields=status_code");
        let (status, body) = graph_get(token.access_token()?, &url, transport)?;
        if status != 200 {
            return Err(adapter_error("instagram", status, &body.to_string()));
        }
        Ok(Json::object(vec![
            ("publish_id", Json::string(publish_id)),
            ("status", Json::string("published")),
            (
                "provider_status",
                body.get("status_code").cloned().unwrap_or(Json::Null),
            ),
        ]))
    }

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError> {
        let access = token.access_token()?;
        let url = format!(
            "{REFRESH_URL}?grant_type=ig_refresh_token&access_token={}",
            form_encode(access)
        );
        let response = transport
            .send(&HttpRequest {
                method: "GET".to_string(),
                url,
                headers: Vec::new(),
                body: None,
            })
            .map_err(transport_error)?;
        if response.status != 200 {
            return Err(adapter_error("instagram", response.status, &response.body));
        }
        let body = crate::json::parse(&response.body).unwrap_or(Json::Null);
        let mut next = token.clone();
        next.access_token = body
            .get("access_token")
            .and_then(Json::as_str)
            .ok_or_else(|| {
                PublishError::auth("refresh_failed", "no access_token in refresh reply")
            })?
            .to_string();
        next.expires_in = body.get("expires_in").and_then(Json::as_u64);
        Ok(next)
    }

    fn revoke(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<(), PublishError> {
        let access = token.access_token()?;
        let url = format!("{GRAPH_BASE}/me/permissions");
        let response = transport
            .send(&HttpRequest {
                method: "DELETE".to_string(),
                url,
                headers: bearer_headers(access, Vec::new()),
                body: None,
            })
            .map_err(transport_error)?;
        if (200..300).contains(&response.status) {
            Ok(())
        } else {
            Err(adapter_error("instagram", response.status, &response.body))
        }
    }
}

fn transport_error(error: String) -> PublishError {
    PublishError::new(
        PublishErrorKind::Transient,
        "transport_error",
        format!("request failed: {error}"),
    )
}

fn access_token(account: &PublisherAccount) -> Result<&TokenBundle, PublishError> {
    account
        .token
        .as_ref()
        .ok_or_else(|| PublishError::auth("token_missing", "Instagram account has no stored token"))
}

fn account_token(account: Option<&PublisherAccount>) -> Result<&TokenBundle, PublishError> {
    account
        .and_then(|account| account.token.as_ref())
        .ok_or_else(|| PublishError::auth("token_missing", "Instagram account has no stored token"))
}

fn user_id(account: &PublisherAccount, token: &TokenBundle) -> Result<String, PublishError> {
    let raw = account
        .external_account_id
        .clone()
        .or_else(|| token.external_account_id.clone())
        .unwrap_or_default();
    if raw.is_empty()
        || !raw
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return Err(PublishError::invalid(
            "instagram_user_id_missing",
            "Instagram account needs a numeric external_account_id",
        ));
    }
    Ok(raw)
}

pub(super) fn public_media_url(url: &str, what: &str) -> Result<String, PublishError> {
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("https://") {
        return Err(PublishError::new(
            PublishErrorKind::StagingRequired,
            "staging_required",
            format!("{what} must be a public HTTPS URL; use Export Bundle or configured staging"),
        ));
    }
    let host = lower
        .trim_start_matches("https://")
        .split(['/', ':', '?'])
        .next()
        .unwrap_or("");
    let private = host.is_empty()
        || host == "localhost"
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || host == "[::1]"
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || (host.starts_with("172.")
            && host
                .split('.')
                .nth(1)
                .and_then(|part| part.parse::<u8>().ok())
                .is_some_and(|second| (16..=31).contains(&second)));
    if private {
        return Err(PublishError::new(
            PublishErrorKind::StagingRequired,
            "staging_required",
            format!("{what} cannot point at a loopback or private host"),
        ));
    }
    Ok(url.to_string())
}

pub(super) fn caption_of(request: &PublishRequest<'_>) -> String {
    request
        .copy
        .get("description")
        .and_then(Json::as_str)
        .or_else(|| request.copy.get("text").and_then(Json::as_str))
        .unwrap_or("")
        .to_string()
}

/// POST one media container and return its id. `what` names the post kind in
/// errors so a failure says which container was being created.
pub(super) fn post_container(
    token: &TokenBundle,
    user_id: &str,
    fields: &[(&str, String)],
    transport: &dyn HttpTransport,
    what: &str,
) -> Result<String, PublishError> {
    let field_refs: Vec<(&str, &str)> = fields
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let url = format!("{GRAPH_BASE}/{user_id}/media");
    let (status, body) = graph_form_post(token.access_token()?, &url, &field_refs, transport)?;
    if status != 200 && status != 201 {
        return Err(adapter_error("instagram", status, &body.to_string()));
    }
    json_string(&body, &["id"]).ok_or_else(|| {
        PublishError::new(
            PublishErrorKind::Permanent,
            "container_id_missing",
            format!("{what} container replied without an id"),
        )
    })
}

pub(super) fn wait_finished(
    access: &str,
    container_id: &str,
    transport: &dyn HttpTransport,
) -> Result<(), PublishError> {
    let url = format!("{GRAPH_BASE}/{container_id}?fields=status_code");
    for attempt in 0..POLL_ATTEMPTS {
        let (status, body) = graph_get(access, &url, transport)?;
        if status != 200 {
            return Err(adapter_error("instagram", status, &body.to_string()));
        }
        match body.get("status_code").and_then(Json::as_str) {
            Some("FINISHED") => return Ok(()),
            Some("ERROR" | "EXPIRED") => {
                return Err(PublishError::new(
                    PublishErrorKind::Permanent,
                    "container_failed",
                    format!(
                        "Instagram container ended as {}",
                        body.get("status_code").unwrap_or(&Json::Null)
                    ),
                ));
            }
            _ if attempt + 1 < POLL_ATTEMPTS => {
                std::thread::sleep(POLL_INTERVAL);
            }
            _ => {}
        }
    }
    Err(PublishError::new(
        PublishErrorKind::Transient,
        "container_timeout",
        "Instagram container did not reach FINISHED",
    ))
}

fn publish_container(
    token: &TokenBundle,
    user_id: &str,
    container_id: &str,
    transport: &dyn HttpTransport,
) -> Result<String, PublishError> {
    let url = format!("{GRAPH_BASE}/{user_id}/media_publish");
    let (status, body) = graph_form_post(
        token.access_token()?,
        &url,
        &[("creation_id", container_id)],
        transport,
    )?;
    if status != 200 && status != 201 {
        return Err(adapter_error("instagram", status, &body.to_string()));
    }
    json_string(&body, &["id"]).ok_or_else(|| {
        PublishError::new(
            PublishErrorKind::Permanent,
            "publish_id_missing",
            "Instagram media_publish replied without an id",
        )
    })
}

fn graph_get(
    token: &str,
    url: &str,
    transport: &dyn HttpTransport,
) -> Result<(u16, Json), PublishError> {
    let response = transport
        .send(&HttpRequest {
            method: "GET".to_string(),
            url: url.to_string(),
            headers: bearer_headers(token, Vec::new()),
            body: None,
        })
        .map_err(transport_error)?;
    Ok((
        response.status,
        crate::json::parse(&response.body).unwrap_or(Json::Null),
    ))
}

pub(super) fn graph_form_post(
    token: &str,
    url: &str,
    fields: &[(&str, &str)],
    transport: &dyn HttpTransport,
) -> Result<(u16, Json), PublishError> {
    form_post(
        transport,
        url,
        bearer_headers(
            token,
            vec![("Content-Type", "application/x-www-form-urlencoded")],
        ),
        fields,
    )
}
