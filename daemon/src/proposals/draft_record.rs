use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;

use super::diff::preview_content;
use super::draft::{EditData, Prepared};

impl Prepared {
    pub fn action(&self) -> Action {
        Action {
            class: ActionClass::Write,
            tool: self.kind.tool().to_string(),
            target: Target {
                kind: TargetKind::Path,
                value: self.target.clone(),
                display: Some(self.target.clone()),
            },
            intent: String::new(),
            content_summary: Some(preview_content(&self.render)),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: true,
        }
    }

    pub fn record_json(&self, now: &str) -> Json {
        let mut entries = vec![
            ("event".to_string(), Json::string("proposed")),
            ("proposal_id".to_string(), Json::string(&self.proposal_id)),
            ("run_id".to_string(), Json::string(&self.run_id)),
            ("run_type".to_string(), Json::string(self.run_type.as_str())),
            ("origin".to_string(), Json::string(self.origin.as_str())),
            ("kind".to_string(), Json::string(self.kind.as_str())),
            ("bot_id".to_string(), Json::string(&self.bot_id)),
            ("target".to_string(), Json::string(&self.target)),
            ("target_abs".to_string(), Json::string(&self.target_abs)),
            ("summary".to_string(), Json::string(&self.summary)),
            ("render".to_string(), Json::string(&self.render)),
            ("diff".to_string(), self.diff.clone()),
            ("created_at".to_string(), Json::string(now)),
        ];
        if let Some(skill_id) = &self.skill_id {
            entries.push(("skill_id".to_string(), Json::string(skill_id)));
        }
        if !self.files.is_empty() {
            let files = self
                .files
                .iter()
                .map(|file| {
                    Json::object(vec![
                        ("path", Json::string(&file.path)),
                        ("content", Json::string(&file.content)),
                        ("sha256", Json::string(&file.sha256)),
                    ])
                })
                .collect();
            entries.push(("files".to_string(), Json::Array(files)));
        }
        if let Some(edit) = &self.edit {
            entries.extend(edit_entries(edit));
        }
        Json::Object(entries)
    }
}

fn edit_entries(edit: &EditData) -> Vec<(String, Json)> {
    vec![
        ("change".to_string(), Json::string(&edit.change)),
        ("path".to_string(), Json::from(edit.path.clone())),
        ("file".to_string(), Json::from(edit.file.clone())),
        ("before".to_string(), Json::from(edit.before.clone())),
        ("after".to_string(), Json::from(edit.after.clone())),
        (
            "old_sha256".to_string(),
            Json::from(edit.old_sha256.clone()),
        ),
        (
            "new_sha256".to_string(),
            Json::from(edit.new_sha256.clone()),
        ),
        ("delete".to_string(), Json::from(edit.delete)),
    ]
}
