//! Listing the skills a source holds at one commit, for the person to pick
//! from. Nothing is installed or run; every entry is `unverified` unless the commit is signed by a trusted key,
//! because Hutch has not reviewed any outside catalog.

use std::path::Path;

use crate::json::Json;

use super::source::{self, Spec};

const MAX_LISTED: usize = 200;

pub fn browse(app_data: &Path, spec: &Spec) -> Result<Json, String> {
    let token = crate::subscription::encoding::random_token(12)?.replace(['-', '_'], "x");
    let work = super::managed::root(app_data).join("browse").join(token);
    let result = list(app_data, spec, &work);
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn list(app_data: &Path, spec: &Spec, work: &Path) -> Result<Json, String> {
    let fetched = source::fetch(spec, work)?;
    let signer = super::signers::verify(app_data, &fetched);
    let trust = if signer.is_some() {
        "signed"
    } else {
        "unverified"
    };
    let tree = fetched.tree("")?;
    let mut rows = Vec::new();
    for folder in source::skill_folders(&tree).into_iter().take(MAX_LISTED) {
        let file = if folder == "." {
            "SKILL.md".to_string()
        } else {
            format!("{folder}/SKILL.md")
        };
        let Some(entry) = tree.iter().find(|e| e.path == file) else {
            continue;
        };
        let front = fetched
            .blob(&entry.object)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| super::frontmatter::parse_skill_md(&text).ok())
            .map(|(front, _)| front);
        rows.push(Json::object(vec![
            ("folder", Json::string(&folder)),
            (
                "name",
                Json::from(front.as_ref().and_then(|f| f.name.clone())),
            ),
            (
                "description",
                Json::from(front.as_ref().and_then(|f| f.description.clone())),
            ),
            (
                "version",
                Json::from(front.as_ref().and_then(|f| f.version.clone())),
            ),
            ("readable", Json::from(front.is_some())),
            ("trust", Json::string(trust)),
        ]));
    }
    Ok(Json::object(vec![
        ("repo", Json::string(&spec.repo)),
        ("commit", Json::string(&fetched.commit)),
        ("signed_by", Json::from(signer)),
        ("skills", Json::Array(rows)),
    ]))
}
