//! The network half of staging: presigned URLs, uploads, deletes and the
//! per-publish stage → publish → delete cycle. Object keys are random so a
//! URL cannot be guessed, and every staged object is deleted after publish.

use crate::json::Json;
use crate::provider::{BinaryHttpRequest, HttpRequest};
use crate::studio::platform::{AdapterKind, Platform};
use crate::studio::util::{parse_utc, resolve_workspace_path, set};
use crate::studio::{StudioService, util};
use crate::subscription::encoding::random_bytes;

use super::sigv4::{Scope, Target, presign_query};
use super::{Config, Keys, URL_TTL_SECONDS, is_ready, load_config, load_keys};
use crate::studio::publisher::{PublishError, PublishErrorKind};

/// The media JSON the adapter should see plus the objects to delete after.
pub struct Staged {
    pub media: Json,
    keys: Vec<String>,
}

fn amz_date(epoch: i64) -> String {
    util::format_utc(epoch)
        .chars()
        .filter(|ch| !matches!(ch, '-' | ':'))
        .collect()
}

fn host_of(endpoint: &str) -> &str {
    endpoint.strip_prefix("https://").unwrap_or(endpoint)
}

pub(super) fn presigned_url(
    config: &Config,
    keys: &Keys,
    method: &str,
    key: &str,
    now_epoch: i64,
) -> String {
    let scope = Scope {
        access_key_id: &keys.access_key_id,
        secret_access_key: &keys.secret_access_key,
        region: &config.region,
        service: "s3",
    };
    let path = format!("/{}/{key}", config.bucket);
    let target = Target {
        method,
        host: host_of(&config.endpoint),
        path: &path,
    };
    let query = presign_query(&scope, &target, &amz_date(now_epoch), URL_TTL_SECONDS);
    format!(
        "{}{}?{query}",
        config.endpoint,
        super::sigv4::encode_path(&path)
    )
}

fn random_key(config: &Config, extension: &str) -> Result<String, String> {
    let bytes = random_bytes(16)?;
    let name: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{}{name}.{extension}", config.key_prefix))
}

fn content_type(extension: &str) -> &'static str {
    match extension {
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

fn upload(
    service: &StudioService,
    config: &Config,
    keys: &Keys,
    key: &str,
    body: Vec<u8>,
    mime: &str,
) -> Result<(), String> {
    let now = now_epoch()?;
    let request = BinaryHttpRequest {
        method: "PUT".to_string(),
        url: presigned_url(config, keys, "PUT", key, now),
        headers: vec![("Content-Type".to_string(), mime.to_string())],
        body,
    };
    let response = service.transport.send_bytes(&request)?;
    if (200..300).contains(&response.status) {
        Ok(())
    } else {
        Err(format!(
            "storage refused the upload with HTTP {}",
            response.status
        ))
    }
}

fn delete_object(
    service: &StudioService,
    config: &Config,
    keys: &Keys,
    key: &str,
) -> Result<(), String> {
    let request = HttpRequest {
        method: "DELETE".to_string(),
        url: presigned_url(config, keys, "DELETE", key, now_epoch()?),
        headers: Vec::new(),
        body: None,
    };
    let response = service.transport.send(&request)?;
    if (200..300).contains(&response.status) || response.status == 404 {
        Ok(())
    } else {
        Err(format!(
            "storage refused the delete with HTTP {}",
            response.status
        ))
    }
}

fn now_epoch() -> Result<i64, String> {
    parse_utc(&crate::time::now_rfc3339())
}

/// Upload, read back through a presigned GET and delete one tiny object.
pub(super) fn round_trip(
    service: &StudioService,
    config: &Config,
    keys: &Keys,
    now: i64,
) -> Result<(), String> {
    let key = random_key(config, "txt")?;
    let body = b"hutch staging test".to_vec();
    upload(service, config, keys, &key, body.clone(), "text/plain")?;
    let get = HttpRequest {
        method: "GET".to_string(),
        url: presigned_url(config, keys, "GET", &key, now),
        headers: Vec::new(),
        body: None,
    };
    let fetched = service.transport.send(&get)?;
    let cleanup = delete_object(service, config, keys, &key);
    if fetched.status != 200 || fetched.body.as_bytes() != body.as_slice() {
        return Err(format!(
            "the presigned read-back returned HTTP {}",
            fetched.status
        ));
    }
    cleanup
}

fn stage_one(
    service: &StudioService,
    config: &Config,
    keys: &Keys,
    relative: &str,
    staged: &mut Vec<String>,
) -> Result<String, PublishError> {
    let path = resolve_workspace_path(&service.workspace, relative, "staged media")
        .map_err(|(_, code, message)| PublishError::invalid(&code, message))?;
    let extension = crate::studio::platform::extension(relative);
    let bytes = std::fs::read(&path).map_err(|error| {
        PublishError::new(
            PublishErrorKind::Transient,
            "media_read_failed",
            format!("cannot read media for staging: {error}"),
        )
    })?;
    let key = random_key(config, &extension).map_err(|message| {
        PublishError::new(PublishErrorKind::Permanent, "staging_random", message)
    })?;
    let failure = |message: String| {
        PublishError::new(
            PublishErrorKind::Transient,
            "staging_upload_failed",
            service.scrub_text(&message),
        )
    };
    upload(service, config, keys, &key, bytes, content_type(&extension)).map_err(failure)?;
    staged.push(key.clone());
    now_epoch()
        .map(|now| presigned_url(config, keys, "GET", &key, now))
        .map_err(failure)
}

fn missing(entry: &Json, url_key: &str, path_key: &str) -> Option<String> {
    let has_url = entry
        .get(url_key)
        .and_then(Json::as_str)
        .is_some_and(|url| !url.is_empty());
    let path = entry.get(path_key).and_then(Json::as_str).unwrap_or("");
    (!has_url && !path.is_empty()).then(|| path.to_string())
}

/// Stage whatever local media the Instagram adapter needs a URL for. Returns
/// `None` when the platform needs no staging or staging is not configured,
/// and the adapter then reports `staging_required` itself.
pub fn stage_for_publish(
    service: &StudioService,
    platform: Platform,
    media: Option<&Json>,
) -> Result<Option<Staged>, PublishError> {
    let Some(media) = media else {
        return Ok(None);
    };
    if platform.spec().adapter != AdapterKind::Instagram || !is_ready(service) {
        return Ok(None);
    }
    let (Some(config), Ok(keys)) = (load_config(service).ok().flatten(), load_keys(service)) else {
        return Ok(None);
    };
    let mut copy = media.clone();
    let mut staged = Vec::new();
    let outcome = fill_urls(service, &config, &keys, &mut copy, &mut staged);
    let result = Staged {
        media: copy,
        keys: staged,
    };
    match outcome {
        Ok(()) if !result.keys.is_empty() => Ok(Some(result)),
        Ok(()) => Ok(None),
        Err(failure) => {
            release(service, &result);
            Err(failure)
        }
    }
}

fn fill_urls(
    service: &StudioService,
    config: &Config,
    keys: &Keys,
    media: &mut Json,
    staged: &mut Vec<String>,
) -> Result<(), PublishError> {
    if let Some(path) = missing(media, "public_url", "path") {
        let url = stage_one(service, config, keys, &path, staged)?;
        set(media, "public_url", Json::string(url));
    }
    if let Some(path) = missing(media, "cover_public_url", "cover_path") {
        let url = stage_one(service, config, keys, &path, staged)?;
        set(media, "cover_public_url", Json::string(url));
    }
    let slides = media.get("slides").and_then(Json::as_array).unwrap_or(&[]);
    let mut filled = Vec::with_capacity(slides.len());
    for slide in slides {
        let mut slide = slide.clone();
        if let Some(path) = missing(&slide, "public_url", "path") {
            let url = stage_one(service, config, keys, &path, staged)?;
            set(&mut slide, "public_url", Json::string(url));
        }
        filled.push(slide);
    }
    if !filled.is_empty() {
        set(media, "slides", Json::Array(filled));
    }
    Ok(())
}

/// Delete every staged object. Failures are counted, never swallowed: the
/// summary goes into the publish receipt so a leftover object is visible.
pub fn release(service: &StudioService, staged: &Staged) -> Json {
    let (Some(config), Ok(keys)) = (load_config(service).ok().flatten(), load_keys(service)) else {
        return summary(0, staged.keys.len());
    };
    let failed = staged
        .keys
        .iter()
        .filter(|key| delete_object(service, &config, &keys, key).is_err())
        .count();
    summary(staged.keys.len() - failed, failed)
}

fn summary(deleted: usize, failed: usize) -> Json {
    Json::object(vec![
        ("deleted", Json::from(deleted as u64)),
        ("delete_failed", Json::from(failed as u64)),
    ])
}
