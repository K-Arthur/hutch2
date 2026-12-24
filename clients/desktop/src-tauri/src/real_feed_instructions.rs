//! Feed instructions through the daemon.
//!
//! The daemon owns the text and its versions (`/v1/feed/instructions`); the
//! desktop keeps no copy, so a failure is reported, never shown as an empty
//! document. Before the daemon owned them, instructions lived in
//! `desktop/feed-instructions.md`. That file is imported once when the daemon
//! has nothing saved, then left untouched. If the daemon refuses that file (too
//! long, say) or it cannot be read, the editor still opens: the text is offered
//! as an unsaved draft so it can be shortened, and the reason is reported.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;

const PATH: &str = "/v1/feed/instructions";
const READ_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const EARLIER_SHOWN: usize = 10;
pub const IMPORT_LABEL: &str = "Imported from this computer";
const NOT_CONNECTED: &str = "The Hutch daemon service is not connected. Choose Retry to start it.";

fn legacy_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("feed-instructions.md")
}

fn connected(client: Option<&DaemonClient>) -> Result<&DaemonClient, String> {
    client.ok_or_else(|| NOT_CONNECTED.to_string())
}

pub fn get_instructions(client: Option<&DaemonClient>, app_data: &Path) -> Result<Value, String> {
    load(connected(client)?, app_data).map(|(doc, import)| shape(&doc, import.as_ref()))
}

pub fn save_instructions(
    client: Option<&DaemonClient>,
    content: &str,
    note: &str,
) -> Result<Value, String> {
    let mut body = json!({ "content": content });
    let label = note.trim();
    if !label.is_empty() {
        body["label"] = json!(label);
    }
    connected(client)?
        .request("PUT", PATH, Some(&body), WRITE_TIMEOUT)
        .map(|doc| shape(&doc, None))
}

pub fn restore_version(client: Option<&DaemonClient>, version_id: &str) -> Result<Value, String> {
    let body = json!({ "version_id": version_id });
    connected(client)?
        .request(
            "POST",
            &format!("{PATH}/restore"),
            Some(&body),
            WRITE_TIMEOUT,
        )
        .map(|doc| shape(&doc, None))
}

/// Why the earlier desktop file was not imported, and its text when it could
/// be read, so the person can fix it rather than lose it.
struct ImportProblem {
    reason: String,
    draft: Option<String>,
}

/// The daemon's document, importing the earlier desktop file once if the
/// daemon has nothing saved yet. A file that cannot be imported is reported
/// beside the document; it never stops the document from loading.
fn load(client: &DaemonClient, app_data: &Path) -> Result<(Value, Option<ImportProblem>), String> {
    let doc = client.get(PATH, READ_TIMEOUT)?;
    if doc.get("exists").and_then(Value::as_bool) != Some(false) {
        return Ok((doc, None));
    }
    let text = match legacy_text(app_data) {
        Ok(Some(text)) => text,
        Ok(None) => return Ok((doc, None)),
        Err(reason) => {
            let problem = ImportProblem {
                reason: format!(
                    "Your earlier instructions on this computer could not be imported: {reason}"
                ),
                draft: None,
            };
            return Ok((doc, Some(problem)));
        }
    };
    let body = json!({ "content": text, "label": IMPORT_LABEL });
    match client.request("PUT", PATH, Some(&body), WRITE_TIMEOUT) {
        Ok(saved) => Ok((saved, None)),
        Err(reason) => {
            let problem = ImportProblem {
                reason: format!(
                    "Your earlier instructions on this computer were not imported: {reason}"
                ),
                draft: Some(text),
            };
            Ok((doc, Some(problem)))
        }
    }
}

fn legacy_text(app_data: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(legacy_path(app_data)) {
        Ok(text) if !text.trim().is_empty() => Ok(Some(text)),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "cannot read the earlier feed instructions file: {error}"
        )),
    }
}

/// What the desktop shows: the current text and the earlier versions. The
/// daemon's newest version is the current text, so it is not listed as earlier.
/// `draft` is unsaved text from an earlier desktop file the daemon refused.
fn shape(doc: &Value, import: Option<&ImportProblem>) -> Value {
    let earlier: Vec<Value> = doc
        .get("versions")
        .and_then(Value::as_array)
        .map(|all| all.iter().skip(1).take(EARLIER_SHOWN).cloned().collect())
        .unwrap_or_default();
    json!({
        "content": doc.get("content").cloned().unwrap_or_else(|| json!("")),
        "exists": doc.get("exists").cloned().unwrap_or(Value::Bool(false)),
        "updated_at": doc.get("updated_at").cloned().unwrap_or(Value::Null),
        "versions": earlier,
        "import_error": import.map_or(Value::Null, |problem| json!(problem.reason)),
        "draft": import
            .and_then(|problem| problem.draft.as_deref())
            .map_or(Value::Null, |text| json!(text)),
    })
}

#[cfg(test)]
#[path = "real_feed_instructions_tests.rs"]
mod tests;
