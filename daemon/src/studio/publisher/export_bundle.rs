//! Local Export Bundle packager (track B zero-cloud fallback). It writes one
//! folder per platform item with media/slides, cover, captions, copy, metadata,
//! a SHA-256 manifest and a manual upload checklist. No network is touched.

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::studio::platform::Platform;
use crate::studio::util::now_rfc3339;
use crate::studio::util::{RouteError, error, safe_relative_path, slug};

#[path = "export_bundle_files.rs"]
mod files;
use files::{checklist, write_manifest};

use super::{
    PublishError, PublishReceipt, PublishRequest, ReceiptStatus, SocialPublisher, TokenBundle,
};

pub struct ExportBundlePublisher;

impl SocialPublisher for ExportBundlePublisher {
    fn id(&self) -> &'static str {
        "export_bundle"
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        _transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError> {
        let plan = crate::json::parse(
            &fs::read_to_string(crate::studio::store::plan_path(
                request.app_data,
                request.plan_id,
            ))
            .unwrap_or_default(),
        )
        .map_err(|_| PublishError::invalid("bundle_failed", "cannot read plan for export"))?;
        let item = crate::studio::model::find_item(&plan, request.item_id)
            .cloned()
            .ok_or_else(|| PublishError::invalid("bundle_failed", "item missing for export"))?;
        let root = request.app_data.join("studio").join("exports");
        let bundle = write_bundle(&plan, &item, request.workspace, &root).map_err(
            |(_, code, message)| {
                PublishError::new(super::PublishErrorKind::Permanent, &code, message)
            },
        )?;
        Ok(PublishReceipt {
            publish_id: format!("export-{}", crate::studio::util::next_id("bundle")),
            post_url: None,
            status: ReceiptStatus::Published,
            metadata: Json::object(vec![
                ("dry_run", Json::from(false)),
                ("export_bundle", bundle.clone()),
            ]),
        })
    }

    fn poll_status(
        &self,
        _publish_id: &str,
        _account: Option<&super::PublisherAccount>,
        _transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError> {
        Ok(Json::object(vec![("status", Json::string("completed"))]))
    }

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        _transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError> {
        Ok(token.clone())
    }

    fn revoke(
        &self,
        _token: &TokenBundle,
        _transport: &dyn HttpTransport,
    ) -> Result<(), PublishError> {
        Ok(())
    }
}

pub fn write_bundle(
    plan: &Json,
    item: &Json,
    workspace: &Path,
    output_root: &Path,
) -> Result<Json, RouteError> {
    let platform_name = item
        .get("platform")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let platform = Platform::parse(platform_name);
    let campaign = plan
        .get("campaign")
        .and_then(|c| c.get("name"))
        .and_then(Json::as_str)
        .unwrap_or("plan");
    let folder = format!(
        "{}-{}",
        slug(campaign, "plan"),
        slug(platform_name, "platform")
    );
    let bundle_dir = output_root.join(folder);
    fs::create_dir_all(&bundle_dir).map_err(|err| {
        error(
            500,
            "export_failed",
            format!("cannot create bundle directory: {err}"),
        )
    })?;
    let mut files = Vec::new();
    copy_media(item, workspace, &bundle_dir, &mut files)?;
    copy_cover(item, workspace, &bundle_dir, &mut files)?;
    write_text(
        &bundle_dir.join("captions.srt"),
        &captions_srt(item),
        &mut files,
    )?;
    write_text(&bundle_dir.join("copy.txt"), &copy_text(item), &mut files)?;
    let metadata = metadata_json(plan, item, platform);
    write_text(
        &bundle_dir.join("metadata.json"),
        &format!("{metadata}\n"),
        &mut files,
    )?;
    write_text(
        &bundle_dir.join("checklist.md"),
        &checklist(platform_name, platform, is_item_synthetic(item)),
        &mut files,
    )?;
    write_manifest(&bundle_dir, &files)?;
    Ok(Json::object(vec![
        ("bundle_dir", Json::string(bundle_dir.to_string_lossy())),
        (
            "files",
            Json::Array(files.iter().map(Json::string).collect()),
        ),
    ]))
}

fn is_item_synthetic(item: &Json) -> bool {
    item.get("copy")
        .and_then(|c| c.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(true)
        || item
            .get("media")
            .and_then(|m| m.get("altered_or_synthetic_content"))
            .and_then(Json::as_bool)
            == Some(true)
}
fn copy_media(
    item: &Json,
    workspace: &Path,
    out: &Path,
    files: &mut Vec<String>,
) -> Result<(), RouteError> {
    let Some(media) = item.get("media").filter(|m| m.as_object().is_some()) else {
        return Ok(());
    };
    if let Some(slides) = media.get("slides").and_then(Json::as_array) {
        for (index, slide) in slides.iter().enumerate() {
            let path = slide
                .as_str()
                .or_else(|| slide.get("path").and_then(Json::as_str))
                .unwrap_or("");
            let source = resolve_source(workspace, path)?;
            let extension = source
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| "jpg".to_string());
            let name = format!("slide-{:02}.{extension}", index + 1);
            copy_file(&source, &out.join(&name), &name, files)?;
        }
    }
    if let Some(path) = media.get("path").and_then(Json::as_str) {
        let source = resolve_source(workspace, path)?;
        let extension = source
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| "mp4".to_string());
        let name = format!("video.{extension}");
        copy_file(&source, &out.join(&name), &name, files)?;
    }
    Ok(())
}
fn copy_cover(
    item: &Json,
    workspace: &Path,
    out: &Path,
    files: &mut Vec<String>,
) -> Result<(), RouteError> {
    let Some(cover) = item
        .get("media")
        .and_then(|m| m.get("cover_path"))
        .and_then(Json::as_str)
    else {
        return Ok(());
    };
    let source = resolve_source(workspace, cover)?;
    let extension = source
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "jpg".to_string());
    let name = format!("cover.{extension}");
    copy_file(&source, &out.join(&name), &name, files)
}
fn resolve_source(workspace: &Path, path: &str) -> Result<PathBuf, RouteError> {
    if !safe_relative_path(path) {
        return Err(error(400, "invalid_media_path", "media path is not safe"));
    }
    let candidate = workspace.join(path);
    std::fs::canonicalize(&candidate).map_err(|_| {
        error(
            404,
            "media_missing",
            format!("media file is missing: {path}"),
        )
    })
}
fn copy_file(
    source: &Path,
    target: &Path,
    name: &str,
    files: &mut Vec<String>,
) -> Result<(), RouteError> {
    fs::copy(source, target)
        .map_err(|err| error(500, "export_failed", format!("cannot copy {name}: {err}")))?;
    files.push(name.to_string());
    Ok(())
}

fn write_text(path: &Path, contents: &str, files: &mut Vec<String>) -> Result<(), RouteError> {
    fs::write(path, contents).map_err(|err| {
        error(
            500,
            "export_failed",
            format!("cannot write bundle file: {err}"),
        )
    })?;
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        files.push(name.to_string());
    }
    Ok(())
}

fn captions_srt(item: &Json) -> String {
    let copy = item.get("copy").cloned().unwrap_or(Json::Null);
    let text = copy
        .get("captions")
        .and_then(Json::as_str)
        .or_else(|| copy.get("description").and_then(Json::as_str))
        .or_else(|| copy.get("text").and_then(Json::as_str))
        .unwrap_or("");
    if text.trim().is_empty() {
        return String::new();
    }
    let end_ms = item
        .get("media")
        .and_then(|m| m.get("duration_us"))
        .and_then(Json::as_u64)
        .unwrap_or(3_000_000)
        / 1000;
    format!(
        "1\n00:00:00,000 --> 00:00:{:02},{:03}\n{}\n",
        (end_ms / 1000).min(59),
        end_ms % 1000,
        text.trim()
    )
}

fn copy_text(item: &Json) -> String {
    let copy = item.get("copy").cloned().unwrap_or(Json::Null);
    let mut lines = Vec::new();
    if let Some(title) = copy.get("title").and_then(Json::as_str)
        && !title.is_empty()
    {
        lines.push(format!("Title: {title}"));
    }
    if let Some(description) = copy
        .get("description")
        .and_then(Json::as_str)
        .or_else(|| copy.get("text").and_then(Json::as_str))
    {
        lines.push(String::new());
        lines.push(description.to_string());
    }
    if let Some(thread) = copy.get("thread").and_then(Json::as_array) {
        for (index, part) in thread.iter().filter_map(Json::as_str).enumerate() {
            lines.push(format!("{}/{} {}", index + 1, thread.len(), part));
        }
    }
    if let Some(tags) = copy.get("hashtags").and_then(Json::as_array) {
        let joined: Vec<String> = tags
            .iter()
            .filter_map(Json::as_str)
            .map(|tag| {
                if tag.starts_with('#') {
                    tag.to_string()
                } else {
                    format!("#{tag}")
                }
            })
            .collect();
        if !joined.is_empty() {
            lines.push(String::new());
            lines.push(joined.join(" "));
        }
    }
    if let Some(chapters) = copy.get("chapters").and_then(Json::as_array) {
        lines.push(String::new());
        lines.push("Chapters:".to_string());
        for chapter in chapters.iter().filter_map(Json::as_str) {
            lines.push(chapter.to_string());
        }
    }
    format!("{}\n", lines.join("\n").trim_end())
}

fn metadata_json(plan: &Json, item: &Json, platform: Option<Platform>) -> Json {
    let safe_zone = platform
        .map(|value| value.spec().safe_zone)
        .unwrap_or("unknown platform");
    let synthetic = item
        .get("copy")
        .and_then(|c| c.get("altered_or_synthetic_content"))
        .and_then(Json::as_bool)
        == Some(true)
        || item
            .get("media")
            .and_then(|m| m.get("altered_or_synthetic_content"))
            .and_then(Json::as_bool)
            == Some(true);
    let synthetic_provenance = item
        .get("media")
        .and_then(|m| m.get("synthetic_provenance"))
        .cloned()
        .unwrap_or(Json::Null);
    Json::object(vec![
        (
            "plan_id",
            plan.get("plan_id").cloned().unwrap_or(Json::Null),
        ),
        (
            "item_id",
            item.get("item_id").cloned().unwrap_or(Json::Null),
        ),
        (
            "platform",
            item.get("platform").cloned().unwrap_or(Json::Null),
        ),
        ("safe_zone", Json::string(safe_zone)),
        ("altered_or_synthetic_content", Json::from(synthetic)),
        ("synthetic_provenance", synthetic_provenance),
        ("media", item.get("media").cloned().unwrap_or(Json::Null)),
        ("copy", item.get("copy").cloned().unwrap_or(Json::Null)),
        (
            "scheduled_for",
            item.get("scheduled_for").cloned().unwrap_or(Json::Null),
        ),
        (
            "timezone",
            item.get("timezone").cloned().unwrap_or(Json::Null),
        ),
        (
            "content_hash",
            item.get("content_hash").cloned().unwrap_or(Json::Null),
        ),
        ("generated_at", Json::string(now_rfc3339())),
        ("loudness_target_lufs", Json::from(-14.0)),
        ("true_peak_db", Json::from(-1.0)),
    ])
}
