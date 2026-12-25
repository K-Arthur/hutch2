//! The user's own OAuth app per platform (BYO client). The client id and
//! secret are saved together in the OS keychain under
//! `keychain:hutch/<platform>/oauth_app`; reads return only a masked id.

use crate::json::{self, Json};
use crate::studio::StudioService;
use crate::studio::util::{
    RouteError, bad_request, error, not_found, optional_string, optional_u64, reject_unknown,
};

use super::profile::{profile, supported};

pub struct App {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_port: Option<u16>,
}

fn slot(platform: &str) -> String {
    format!("keychain:hutch/{platform}/oauth_app")
}

fn known(platform: &str) -> Result<(), RouteError> {
    profile(platform).map(|_| ()).ok_or_else(|| {
        bad_request(
            "invalid_platform",
            "OAuth sign-in supports youtube, instagram and tiktok",
        )
    })
}

pub fn load(service: &StudioService, platform: &str) -> Result<Option<App>, RouteError> {
    let reference = slot(platform);
    let present = service
        .credentials
        .platform_tokens_present(&reference)
        .map_err(|err| error(502, "credential_store_failed", err))?;
    if !present {
        return Ok(None);
    }
    let raw = service
        .credentials
        .platform_tokens_resolve(&reference)
        .map_err(|err| error(502, "credential_store_failed", err))?;
    let doc = json::parse(&raw)
        .map_err(|_| error(502, "oauth_app_corrupt", "the stored OAuth app is not JSON"))?;
    let text = |key: &str| {
        doc.get(key)
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Ok(Some(App {
        client_id: text("client_id"),
        client_secret: text("client_secret"),
        redirect_port: doc
            .get("redirect_port")
            .and_then(Json::as_u64)
            .and_then(|port| u16::try_from(port).ok()),
    }))
}

fn mask(id: &str) -> String {
    if id.len() <= 8 {
        return "••••".to_string();
    }
    format!("{}…{}", &id[..4], &id[id.len() - 4..])
}

fn entry(service: &StudioService, platform: &str) -> Result<Json, RouteError> {
    let app = load(service, platform)?;
    let label = profile(platform).map_or(platform, |item| item.label);
    let port = app.as_ref().and_then(|item| item.redirect_port);
    Ok(Json::object(vec![
        ("platform", Json::string(platform)),
        ("label", Json::string(label)),
        ("configured", Json::from(app.is_some())),
        (
            "client_id_masked",
            app.as_ref()
                .map_or(Json::Null, |item| Json::string(mask(&item.client_id))),
        ),
        ("redirect_port", Json::from(port.map(u64::from))),
        (
            "redirect_uri",
            Json::string(match port {
                Some(port) => format!("http://127.0.0.1:{port}/callback"),
                None => "http://127.0.0.1:<port>/callback".to_string(),
            }),
        ),
    ]))
}

pub fn list(service: &StudioService) -> Result<Json, RouteError> {
    let apps = supported()
        .iter()
        .map(|platform| entry(service, platform))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json::object(vec![("apps", Json::Array(apps))]))
}

fn credential(body: &Json, key: &str, existing: Option<&str>) -> Result<String, RouteError> {
    let value = optional_string(body, key, "OAuth app")?
        .or_else(|| existing.map(str::to_string))
        .unwrap_or_default();
    let valid = (6..=256).contains(&value.len()) && value.chars().all(|ch| ch.is_ascii_graphic());
    if valid {
        Ok(value)
    } else {
        Err(bad_request(
            "invalid_oauth_app",
            format!("{key} must be 6-256 visible characters"),
        ))
    }
}

pub fn put(service: &StudioService, platform: &str, body: &Json) -> Result<Json, RouteError> {
    known(platform)?;
    reject_unknown(
        body,
        &["client_id", "client_secret", "redirect_port"],
        "OAuth app",
    )?;
    let existing = load(service, platform)?;
    let client_id = credential(
        body,
        "client_id",
        existing.as_ref().map(|a| a.client_id.as_str()),
    )?;
    let client_secret = credential(
        body,
        "client_secret",
        existing.as_ref().map(|a| a.client_secret.as_str()),
    )?;
    let port = match optional_u64(body, "redirect_port", "OAuth app")? {
        Some(port) if (1024..=65535).contains(&port) => Some(port),
        Some(_) => {
            return Err(bad_request(
                "invalid_redirect_port",
                "redirect_port must be between 1024 and 65535",
            ));
        }
        None => existing.and_then(|app| app.redirect_port.map(u64::from)),
    };
    let secret = Json::object(vec![
        ("client_id", Json::string(client_id)),
        ("client_secret", Json::string(client_secret)),
        ("redirect_port", Json::from(port)),
    ]);
    service
        .credentials
        .platform_tokens_store(&slot(platform), &secret.to_string())
        .map_err(|err| error(502, "credential_store_failed", err))?;
    entry(service, platform)
}

pub fn remove(service: &StudioService, platform: &str) -> Result<Json, RouteError> {
    known(platform)?;
    let removed = service
        .credentials
        .platform_tokens_remove(&slot(platform))
        .map_err(|err| error(502, "credential_store_failed", err))?;
    if !removed {
        return Err(not_found(
            "oauth_app_not_found",
            format!("no OAuth app is saved for {platform}"),
        ));
    }
    entry(service, platform)
}
