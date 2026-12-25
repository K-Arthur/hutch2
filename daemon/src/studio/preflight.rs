//! Read-only pre-flight report for one item: the rows the inspector shows
//! before approval. Every row is derived from the stored item, the validation
//! violations, the account's token health and the staging setup, so the UI
//! never guesses. Nothing here writes state or touches the network.

use crate::json::Json;

use super::platform::{Platform, Violation};

mod rows;
mod service;

use rows::{account_row, characters_row, media_rows, platform_rows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountHealth {
    Connected,
    Expiring,
    Expired,
    ReauthRequired,
    Missing,
    NotNeeded,
}

pub struct Env {
    pub account: AccountHealth,
    pub staging_ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Pass,
    Warn,
    Fail,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

struct Row {
    id: &'static str,
    label: &'static str,
    status: Status,
    detail: String,
}

impl Row {
    fn new(
        id: &'static str,
        label: &'static str,
        status: Status,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id,
            label,
            status,
            detail: detail.into(),
        }
    }

    fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id)),
            ("label", Json::string(self.label)),
            ("status", Json::string(self.status.as_str())),
            ("detail", Json::string(&self.detail)),
        ])
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Duration,
    Aspect,
    Thumbnail,
    Codec,
    Characters,
    Settings,
}

fn group_of(violation: &Violation) -> Group {
    let code = violation.code.as_str();
    match code {
        "duration_out_of_range"
        | "media_required"
        | "media_path_invalid"
        | "media_hash_invalid" => Group::Duration,
        "aspect_ratio_invalid" | "media_dimensions_missing" => Group::Aspect,
        _ if code.starts_with("thumbnail_") || code.starts_with("cover_") => Group::Thumbnail,
        _ if code.starts_with("video_codec") || code == "video_container_unsupported" => {
            Group::Codec
        }
        _ if violation.field.starts_with("copy") => Group::Characters,
        _ => Group::Settings,
    }
}

fn first_in(violations: &[Violation], group: Group) -> Option<&Violation> {
    violations.iter().find(|item| group_of(item) == group)
}

/// Build the report. `violations` come from the same validator the approval
/// gate uses, so a failing row here always matches a refused approval.
pub fn compute(item: &Json, violations: &[Violation], env: &Env) -> Json {
    let platform = item
        .get("platform")
        .and_then(Json::as_str)
        .and_then(Platform::parse);
    let mode = item
        .get("publish_mode")
        .and_then(Json::as_str)
        .unwrap_or("dry_run");
    let mut rows = Vec::new();
    if let Some(platform) = platform {
        let spec = platform.spec();
        let media = item
            .get("media")
            .filter(|value| value.as_object().is_some());
        media_rows(media, &spec, violations, &mut rows);
        rows.push(characters_row(item.get("copy"), &spec, violations));
        platform_rows(platform, &spec, media, mode, violations, env, &mut rows);
    }
    if let Some(extra) = first_in(violations, Group::Settings) {
        rows.push(Row::new(
            "settings",
            "Platform settings",
            Status::Fail,
            &extra.message,
        ));
    }
    if platform.is_none() {
        let message = violations
            .first()
            .map_or("unsupported platform", |item| item.message.as_str());
        rows.push(Row::new("settings", "Platform", Status::Fail, message));
    }
    rows.push(account_row(env.account, mode));
    if matches!(platform, Some(Platform::TikTokVideo)) && mode == "direct" {
        rows.push(Row::new(
            "creator_info",
            "Creator Info",
            Status::Warn,
            "Checked at post time",
        ));
    }
    report(platform, mode, &rows)
}

fn report(platform: Option<Platform>, mode: &str, rows: &[Row]) -> Json {
    let count = |status| rows.iter().filter(|row| row.status == status).count() as u64;
    Json::object(vec![
        (
            "platform",
            platform.map_or(Json::Null, |item| Json::string(item.as_str())),
        ),
        ("publish_mode", Json::string(mode)),
        ("blocked", Json::from(count(Status::Fail) > 0)),
        (
            "summary",
            Json::object(vec![
                ("pass", Json::from(count(Status::Pass))),
                ("warn", Json::from(count(Status::Warn))),
                ("fail", Json::from(count(Status::Fail))),
            ]),
        ),
        (
            "checks",
            Json::Array(rows.iter().map(Row::to_json).collect()),
        ),
    ])
}
