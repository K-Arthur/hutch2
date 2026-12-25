//! Creator Studio settings that change how new work is created. Today that is
//! one switch: new TikTok posts default to the Inbox (draft in the TikTok app)
//! instead of a direct post, the safer choice until the account is audited.
//! Stored in `<app-data>/studio/settings.json`; it holds no secrets.

use crate::json::{self, Json};
use crate::studio::util::{RouteError, error, optional_bool, reject_unknown, set};
use crate::studio::{StudioService, store};
use crate::supervisor::paths::write_atomic;

const KEY: &str = "tiktok_inbox_default";

fn path(service: &StudioService) -> std::path::PathBuf {
    store::studio_root(&service.app_data).join("settings.json")
}

fn load(service: &StudioService) -> Result<Json, RouteError> {
    match std::fs::read_to_string(path(service)) {
        Ok(text) => json::parse(&text)
            .map_err(|err| error(500, "settings_corrupt", format!("studio settings: {err}"))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Json::object(vec![])),
        Err(err) => Err(error(
            500,
            "settings_unreadable",
            format!("cannot read studio settings: {err}"),
        )),
    }
}

/// New TikTok posts go to the Inbox unless the user turned the safeguard off.
pub fn tiktok_inbox_default(service: &StudioService) -> Result<bool, RouteError> {
    Ok(load(service)?
        .get(KEY)
        .and_then(Json::as_bool)
        .unwrap_or(true))
}

pub fn view(service: &StudioService) -> Result<Json, RouteError> {
    Ok(Json::object(vec![(
        KEY,
        Json::from(tiktok_inbox_default(service)?),
    )]))
}

pub fn put(service: &StudioService, body: &Json) -> Result<Json, RouteError> {
    reject_unknown(body, &[KEY], "studio settings")?;
    let mut doc = load(service)?;
    if let Some(value) = optional_bool(body, KEY, "studio settings")? {
        set(&mut doc, KEY, Json::from(value));
    }
    write_atomic(&path(service), &format!("{doc}\n")).map_err(|err| {
        error(
            500,
            "settings_write_failed",
            format!("cannot write studio settings: {err}"),
        )
    })?;
    view(service)
}

/// The publish mode a new item starts with when the request names none.
pub fn default_mode_for(
    service: &StudioService,
    platform: &str,
) -> Result<&'static str, RouteError> {
    let tiktok = crate::studio::platform::Platform::parse(platform)
        == Some(crate::studio::platform::Platform::TikTokVideo);
    Ok(if tiktok && tiktok_inbox_default(service)? {
        "inbox"
    } else {
        "dry_run"
    })
}
