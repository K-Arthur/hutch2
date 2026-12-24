//! Thumbnail route/tool handling and workspace-relative frame output.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::media::util::{
    error, optional_string, reject_unknown, resolve_workspace_file, safe_relative_file, set,
    string_field, u64_field,
};
use crate::media::{MediaService, RouteError};

static THUMB_COUNTER: AtomicU64 = AtomicU64::new(1);

impl MediaService {
    pub fn thumbnail(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["path", "at_us", "output"], "thumbnail request")?;
        let raw = string_field(body, "path", "thumbnail request")?;
        let at_us = u64_field(body, "at_us", "thumbnail request")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "thumbnail input")?;
        let output_raw = match optional_string(body, "output", "thumbnail request")? {
            Some(value) => value,
            None => {
                let counter = THUMB_COUNTER.fetch_add(1, Ordering::SeqCst);
                format!(
                    "media-out/thumbs/thumb-{}-{counter}.png",
                    crate::time::unix_millis()
                )
            }
        };
        let output_abs = safe_relative_file(&workspace, &output_raw, &["png", "jpg", "jpeg"])?;
        if output_abs.exists() {
            return Err(error(
                409,
                "output_exists",
                "thumbnail output already exists",
            ));
        }
        let fields = vec![
            (
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            ),
            ("at_us".to_string(), Json::from(at_us)),
            (
                "output_path".to_string(),
                Json::string(output_abs.to_string_lossy().to_string()),
            ),
        ];
        let mut result = self.host_call("thumbnail", fields, 45_000)?;
        let relative = output_abs
            .strip_prefix(&workspace)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| output_raw.clone());
        if result.as_object().is_some() {
            set(&mut result, "path", Json::string(relative));
        }
        Ok(result)
    }
}
