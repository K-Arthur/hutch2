//! Bring-your-own media staging for Instagram. Instagram's Graph API fetches
//! media from a public HTTPS URL, so a local render has to be hosted briefly.
//! Tier 1 is a user-owned S3-compatible bucket (AWS S3, Cloudflare R2, MinIO,
//! Backblaze B2): objects get random keys, are served by a 15-minute presigned
//! URL and are deleted right after the publish call. Tier 3, the Export
//! Bundle, is the zero-cloud default and needs no configuration. The
//! endpoint, bucket, region and prefix live in `<app-data>/studio/staging.json`;
//! the access key pair lives only in the OS keychain.

use crate::json::{self, Json};
use crate::studio::util::{
    RouteError, bad_request, error, not_found, optional_string, parse_utc, reject_unknown,
};
use crate::studio::{StudioService, store};
use crate::supervisor::paths::write_atomic;

mod sigv4;
mod transfer;

pub use transfer::{Staged, release, stage_for_publish};

pub const SECRET_REF: &str = "keychain:hutch/instagram/staging";
pub const URL_TTL_SECONDS: u64 = 900;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub key_prefix: String,
}

pub(crate) struct Keys {
    pub access_key_id: String,
    pub secret_access_key: String,
}

fn config_path(service: &StudioService) -> std::path::PathBuf {
    store::studio_root(&service.app_data).join("staging.json")
}

fn read_doc(service: &StudioService) -> Result<Option<Json>, RouteError> {
    match std::fs::read_to_string(config_path(service)) {
        Ok(text) => json::parse(&text)
            .map(Some)
            .map_err(|err| error(500, "staging_corrupt", format!("staging config: {err}"))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(error(
            500,
            "staging_unreadable",
            format!("cannot read staging config: {err}"),
        )),
    }
}

fn write_doc(service: &StudioService, doc: &Json) -> Result<(), RouteError> {
    write_atomic(&config_path(service), &format!("{doc}\n")).map_err(|err| {
        error(
            500,
            "staging_write_failed",
            format!("cannot write staging config: {err}"),
        )
    })
}

fn text_of(doc: &Json, key: &str) -> String {
    doc.get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn load_config(service: &StudioService) -> Result<Option<Config>, RouteError> {
    Ok(read_doc(service)?.map(|doc| Config {
        endpoint: text_of(&doc, "endpoint"),
        bucket: text_of(&doc, "bucket"),
        region: text_of(&doc, "region"),
        key_prefix: text_of(&doc, "key_prefix"),
    }))
}

pub(crate) fn load_keys(service: &StudioService) -> Result<Keys, RouteError> {
    let raw = service
        .credentials
        .platform_tokens_resolve(SECRET_REF)
        .map_err(|_| {
            bad_request(
                "staging_keys_missing",
                "staging has no access key stored; save the key pair again",
            )
        })?;
    let doc = json::parse(&raw).map_err(|_| {
        error(
            502,
            "staging_keys_corrupt",
            "stored staging key is not JSON",
        )
    })?;
    Ok(Keys {
        access_key_id: text_of(&doc, "access_key_id"),
        secret_access_key: text_of(&doc, "secret_access_key"),
    })
}

fn keys_present(service: &StudioService) -> bool {
    service
        .credentials
        .platform_tokens_present(SECRET_REF)
        .unwrap_or(false)
}

/// True when direct Instagram publishing can stage local media itself.
pub fn is_ready(service: &StudioService) -> bool {
    matches!(load_config(service), Ok(Some(_))) && keys_present(service)
}

fn mask(id: &str) -> String {
    if id.len() <= 8 {
        return "••••".to_string();
    }
    format!("{}…{}", &id[..4], &id[id.len() - 4..])
}

pub fn view(service: &StudioService) -> Result<Json, RouteError> {
    let Some(doc) = read_doc(service)? else {
        return Ok(Json::object(vec![
            ("tier", Json::string("export")),
            ("configured", Json::from(false)),
            ("ttl_seconds", Json::from(URL_TTL_SECONDS)),
        ]));
    };
    let present = keys_present(service);
    let masked = match load_keys(service) {
        Ok(keys) if present => Json::string(mask(&keys.access_key_id)),
        _ => Json::Null,
    };
    Ok(Json::object(vec![
        ("tier", Json::string("s3")),
        ("configured", Json::from(present)),
        ("endpoint", Json::string(text_of(&doc, "endpoint"))),
        ("bucket", Json::string(text_of(&doc, "bucket"))),
        ("region", Json::string(text_of(&doc, "region"))),
        ("key_prefix", Json::string(text_of(&doc, "key_prefix"))),
        ("key_present", Json::from(present)),
        ("access_key_id_masked", masked),
        ("ttl_seconds", Json::from(URL_TTL_SECONDS)),
        (
            "last_test",
            doc.get("last_test").cloned().unwrap_or(Json::Null),
        ),
    ]))
}

fn endpoint_of(raw: &str) -> Result<String, RouteError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let Some(host) = trimmed.strip_prefix("https://") else {
        return Err(bad_request(
            "invalid_endpoint",
            "endpoint must be an https:// URL",
        ));
    };
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':'));
    if !valid {
        return Err(bad_request(
            "invalid_endpoint",
            "endpoint must be a bare host such as https://<account>.r2.cloudflarestorage.com",
        ));
    }
    Ok(trimmed.to_string())
}

fn bucket_of(raw: &str) -> Result<String, RouteError> {
    let ok = (3..=63).contains(&raw.len())
        && raw
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-'));
    if ok {
        Ok(raw.to_string())
    } else {
        Err(bad_request(
            "invalid_bucket",
            "bucket must be 3-63 lowercase letters, digits, dots or dashes",
        ))
    }
}

fn region_of(raw: &str) -> Result<String, RouteError> {
    let ok = (1..=32).contains(&raw.len())
        && raw
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if ok {
        Ok(raw.to_string())
    } else {
        Err(bad_request(
            "invalid_region",
            "region must be lowercase letters, digits or dashes (use auto for R2)",
        ))
    }
}

fn prefix_of(raw: &str) -> Result<String, RouteError> {
    let trimmed = raw.trim().trim_matches('/');
    let ok = trimmed.len() <= 64
        && !trimmed.contains("..")
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '.' | '-'));
    if !ok {
        return Err(bad_request(
            "invalid_key_prefix",
            "key prefix may use letters, digits, / _ . - and must stay inside the bucket",
        ));
    }
    Ok(if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}/")
    })
}

fn keys_from(body: &Json, existing: Option<Keys>) -> Result<Keys, RouteError> {
    let id = optional_string(body, "access_key_id", "staging")?;
    let secret = optional_string(body, "secret_access_key", "staging")?;
    let keys = match (id, secret, existing) {
        (Some(id), Some(secret), _) => Keys {
            access_key_id: id,
            secret_access_key: secret,
        },
        (None, None, Some(keys)) => keys,
        _ => {
            return Err(bad_request(
                "staging_keys_required",
                "send access_key_id and secret_access_key together",
            ));
        }
    };
    let id_ok = (16..=128).contains(&keys.access_key_id.len())
        && keys
            .access_key_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric());
    let secret_ok = (16..=256).contains(&keys.secret_access_key.len())
        && keys
            .secret_access_key
            .chars()
            .all(|ch| ch.is_ascii_graphic());
    if id_ok && secret_ok {
        Ok(keys)
    } else {
        Err(bad_request(
            "invalid_staging_keys",
            "access key id or secret has an unexpected shape",
        ))
    }
}

/// Save the bucket settings and, when sent, the key pair (keychain only).
pub fn put(service: &StudioService, body: &Json) -> Result<Json, RouteError> {
    reject_unknown(
        body,
        &[
            "tier",
            "endpoint",
            "bucket",
            "region",
            "key_prefix",
            "access_key_id",
            "secret_access_key",
        ],
        "staging",
    )?;
    if optional_string(body, "tier", "staging")?.is_some_and(|tier| tier != "s3") {
        return Err(bad_request(
            "invalid_tier",
            "send tier s3, or DELETE to return to Export Bundle",
        ));
    }
    let field = |key: &str| optional_string(body, key, "staging");
    let endpoint = endpoint_of(&field("endpoint")?.unwrap_or_default())?;
    let bucket = bucket_of(&field("bucket")?.unwrap_or_default())?;
    let region = region_of(&field("region")?.unwrap_or_default())?;
    let key_prefix = prefix_of(&field("key_prefix")?.unwrap_or_default())?;
    let keys = keys_from(body, load_keys(service).ok())?;
    let secret = Json::object(vec![
        ("access_key_id", Json::string(&keys.access_key_id)),
        ("secret_access_key", Json::string(&keys.secret_access_key)),
    ]);
    service
        .credentials
        .platform_tokens_store(SECRET_REF, &secret.to_string())
        .map_err(|err| error(502, "credential_store_failed", err))?;
    let doc = Json::object(vec![
        ("endpoint", Json::string(endpoint)),
        ("bucket", Json::string(bucket)),
        ("region", Json::string(region)),
        ("key_prefix", Json::string(key_prefix)),
        ("updated_at", Json::string(crate::time::now_rfc3339())),
        ("last_test", Json::Null),
    ]);
    write_doc(service, &doc)?;
    view(service)
}

pub fn remove(service: &StudioService) -> Result<Json, RouteError> {
    let removed = service
        .credentials
        .platform_tokens_remove(SECRET_REF)
        .map_err(|err| error(502, "credential_store_failed", err))?;
    match std::fs::remove_file(config_path(service)) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(error(
                500,
                "staging_write_failed",
                format!("cannot remove staging config: {err}"),
            ));
        }
    }
    Ok(Json::object(vec![
        ("tier", Json::string("export")),
        ("key_removed", Json::from(removed)),
    ]))
}

/// Upload, read back and delete one tiny object, then record the outcome.
pub fn test(service: &StudioService) -> Result<Json, RouteError> {
    let config = load_config(service)?
        .ok_or_else(|| not_found("staging_not_configured", "staging is not configured"))?;
    let keys = load_keys(service)?;
    let now =
        parse_utc(&crate::time::now_rfc3339()).map_err(|msg| error(500, "clock_error", msg))?;
    let outcome = transfer::round_trip(service, &config, &keys, now);
    let (ok, message) = match &outcome {
        Ok(()) => (true, "Upload, read-back and delete succeeded".to_string()),
        Err(message) => (false, service.scrub_text(message)),
    };
    let result = Json::object(vec![
        ("at", Json::string(crate::time::now_rfc3339())),
        ("ok", Json::from(ok)),
        ("message", Json::string(&message)),
    ]);
    if let Some(mut doc) = read_doc(service)? {
        crate::studio::util::set(&mut doc, "last_test", result.clone());
        write_doc(service, &doc)?;
    }
    Ok(result)
}
