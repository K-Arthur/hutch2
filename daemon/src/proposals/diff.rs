use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::supervisor::coding::diff::hunks;

const PREVIEW_CHARS: usize = 4_000;

pub struct Change<'a> {
    pub path_abs: &'a str,
    pub display: &'a str,
    pub kind: &'a str,
    pub old: Option<&'a str>,
    pub new: Option<&'a str>,
}

/// Builds one file entry in the S1.11 diff-artifact shape plus its unified
/// patch text.
pub fn change_json(change: Change<'_>) -> (Json, String) {
    let old_text = change.old.unwrap_or("");
    let new_text = change.new.unwrap_or("");
    let hunks = hunks::make_hunks(old_text, new_text);
    let (added, removed) = hunks::added_removed(&hunks);
    let patch = hunks::render_patch(change.display, &hunks);
    let old_sha = change.old.map(|text| sha256_hex(text.as_bytes()));
    let new_sha = change.new.map(|text| sha256_hex(text.as_bytes()));
    let json = Json::object(vec![
        ("path", Json::string(change.path_abs)),
        ("display_path", Json::string(change.display)),
        ("change", Json::string(change.kind)),
        ("inside_workspace", Json::from(false)),
        ("source", Json::string("proposal")),
        ("old_sha256", Json::from(old_sha)),
        ("new_sha256", Json::from(new_sha)),
        ("added", Json::from(added)),
        ("removed", Json::from(removed)),
        (
            "hunks",
            Json::Array(hunks.iter().map(|hunk| hunk.to_json()).collect()),
        ),
        ("policy", Json::Null),
        ("applied", Json::from(false)),
        ("error", Json::Null),
        ("command", Json::Null),
    ]);
    (json, patch)
}

pub struct ArtifactInput<'a> {
    pub artifact_id: &'a str,
    pub run_id: &'a str,
    pub bot_id: &'a str,
    pub created_at: &'a str,
    pub summary: &'a str,
    pub files: &'a [Json],
    pub patch: &'a str,
}

/// Matches S1.11's coding_diff artifact where the two overlap: artifact kind,
/// id, run, summary, per-file hunks and patch, plus a state field.
pub fn artifact_json(input: ArtifactInput<'_>) -> Json {
    Json::object(vec![
        ("artifact_kind", Json::string("proposal_diff")),
        ("artifact_id", Json::string(input.artifact_id)),
        ("run_id", Json::string(input.run_id)),
        ("bot_id", Json::string(input.bot_id)),
        ("created_at", Json::string(input.created_at)),
        ("summary", Json::string(input.summary)),
        ("files", Json::Array(input.files.to_vec())),
        ("patch", Json::string(input.patch)),
        ("state", Json::string("pending_approval")),
    ])
}

pub fn render_full_contents(skill_id: &str, files: &[(String, String)]) -> String {
    let mut out = format!("skill draft: {skill_id}\n");
    for (path, content) in files {
        out.push_str(&format!("\n=== {path} ===\n"));
        out.push_str(content);
        if !content.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

pub fn preview_content(render: &str) -> String {
    if render.chars().count() <= PREVIEW_CHARS {
        return render.to_string();
    }
    let mut text: String = render.chars().take(PREVIEW_CHARS).collect();
    text.push_str("\n[truncated for intent check]");
    text
}
