//! On-disk check of a YouTube thumbnail: the size claimed in the plan item is
//! never trusted, the file in the workspace is measured.

use crate::json::Json;
use crate::studio::StudioService;
use crate::studio::platform::{THUMBNAIL_MAX_BYTES, Violation};
use crate::studio::util::resolve_workspace_path;

pub(super) fn validate_cover_file(service: &StudioService, media: &Json, out: &mut Vec<Violation>) {
    let Some(cover) = media
        .get("cover_path")
        .and_then(Json::as_str)
        .filter(|path| !path.is_empty())
    else {
        return;
    };
    let violation = |code: &str, message: String| Violation {
        code: code.to_string(),
        field: "media.cover_path".to_string(),
        message,
    };
    let resolved = match resolve_workspace_path(&service.workspace, cover, "thumbnail") {
        Ok(path) => path,
        Err(_) => {
            out.push(violation(
                "thumbnail_file_missing",
                format!("thumbnail file is missing in the workspace: {cover}"),
            ));
            return;
        }
    };
    let size = match std::fs::metadata(&resolved) {
        Ok(meta) => meta.len(),
        Err(error) => {
            out.push(violation(
                "thumbnail_file_unreadable",
                format!("cannot read thumbnail {cover}: {error}"),
            ));
            return;
        }
    };
    if size > THUMBNAIL_MAX_BYTES {
        out.push(violation(
            "thumbnail_too_large",
            format!("thumbnail is {size} bytes; YouTube allows {THUMBNAIL_MAX_BYTES}"),
        ));
    }
}
