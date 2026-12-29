//! Computer approval payloads and picture reads.

use crate::json::Json;

use super::{Computer, classify, locked, preview, screenshots};

impl Computer {
    /// The computer approval payload and (when a page is open) its redacted
    /// picture. A private run never reaches here; a missing browser or failed
    /// capture still answers the typed target and sentence with no picture.
    pub fn approval_preview(
        &self,
        run_id: &str,
        bot_id: &str,
        judged: &classify::Classified,
        intent: &str,
    ) -> Result<Json, String> {
        if run_id.starts_with("private-") {
            return Err("private runs never take a screenshot".to_string());
        }
        let actor = self.actor_name(bot_id);
        let empty = preview::payload(&actor, intent, judged, None, None);
        let Some(session) = self.existing(bot_id) else {
            return Ok(empty);
        };
        let mut guard = locked(&session);
        if !guard.alive()
            || guard.page.url.is_none()
            || guard.lease.as_deref().is_some_and(|lease| lease != run_id)
        {
            return Ok(empty);
        }
        Ok(self.capture_payload(&mut guard, &actor, intent, judged))
    }

    fn actor_name(&self, bot_id: &str) -> String {
        crate::bots::config::load_optional(&self.app_data, bot_id)
            .ok()
            .flatten()
            .map(|bot| {
                if bot.name.trim().is_empty() {
                    bot_id.to_string()
                } else {
                    bot.name
                }
            })
            .unwrap_or_else(|| bot_id.to_string())
    }

    fn capture_payload(
        &self,
        guard: &mut super::Session,
        actor: &str,
        intent: &str,
        judged: &classify::Classified,
    ) -> Json {
        screenshots::sweep(&self.app_data);
        let role = judged.target_role.clone().unwrap_or_default();
        let name = judged.target_name.clone().unwrap_or_default();
        let Ok((artifact_id, path)) = screenshots::reserve(&self.app_data) else {
            return preview::payload(actor, intent, judged, None, None);
        };
        let rect = match guard.capture_preview(&path, &role, &name) {
            Ok(rect) => rect,
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                eprintln!("hutch computer: approval picture skipped: {error}");
                return preview::payload(actor, intent, judged, None, None);
            }
        };
        let now = crate::time::now_rfc3339();
        match screenshots::register(&self.app_data, &artifact_id, &path, &now) {
            Ok(meta) => preview::payload(actor, intent, judged, rect, Some(&meta)),
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                eprintln!("hutch computer: approval picture refused: {error}");
                preview::payload(actor, intent, judged, rect, None)
            }
        }
    }

    /// Reads a stored picture for the approval route; expiry and SHA-256 are
    /// checked against the approval's own metadata.
    pub fn read_screenshot(
        &self,
        artifact_id: &str,
        expires_at: &str,
        sha256: &str,
        now: &str,
    ) -> Option<Vec<u8>> {
        screenshots::read(&self.app_data, artifact_id, expires_at, sha256, now)
    }
}
