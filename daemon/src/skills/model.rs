use std::path::PathBuf;

use hutch_policy::ActionClass;

use crate::json::Json;

use super::gate::GateStatus;

#[derive(Clone, Debug)]
pub struct Skill {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub description: Option<String>,
    pub instructions: String,
    pub declared_tools: Vec<String>,
    pub web_search: bool,
    pub scripts: Vec<SkillScript>,
    pub files: Vec<SkillFile>,
    pub digest: String,
    pub instructions_sha256: String,
}

#[derive(Clone, Debug)]
pub struct SkillScript {
    pub name: String,
    pub path: String,
    pub class: ActionClass,
    pub interpreter: Option<String>,
    pub description: Option<String>,
    pub tool_name: String,
}

#[derive(Clone, Debug)]
pub struct SkillFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub content: FileContent,
}

#[derive(Clone, Debug)]
pub enum FileContent {
    Text(String),
    Hex(String),
}

impl Skill {
    pub fn script(&self, name: &str) -> Option<&SkillScript> {
        self.scripts.iter().find(|script| script.name == name)
    }

    pub fn summary_json(&self, gate: &GateStatus) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("description", Json::from(self.description.clone())),
            ("path", Json::string(self.path.to_string_lossy())),
            ("digest", Json::string(&self.digest)),
            ("web_search", Json::from(self.web_search)),
            (
                "declared_tools",
                Json::Array(self.declared_tools.iter().map(Json::string).collect()),
            ),
            (
                "scripts",
                Json::Array(self.scripts.iter().map(script_json).collect()),
            ),
            ("gate", gate.to_json()),
        ])
    }

    pub fn full_json(&self, gate: &GateStatus) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("description", Json::from(self.description.clone())),
            ("path", Json::string(self.path.to_string_lossy())),
            ("digest", Json::string(&self.digest)),
            ("instructions", Json::string(&self.instructions)),
            (
                "instructions_sha256",
                Json::string(&self.instructions_sha256),
            ),
            ("web_search", Json::from(self.web_search)),
            (
                "declared_tools",
                Json::Array(self.declared_tools.iter().map(Json::string).collect()),
            ),
            (
                "contents",
                Json::Array(self.files.iter().map(file_json).collect()),
            ),
            (
                "scripts",
                Json::Array(self.scripts.iter().map(script_json).collect()),
            ),
            ("gate", gate.to_json()),
            (
                "note",
                Json::string(
                    "Full folder contents are shown here. The skill cannot run until its first-use gate is passed for this digest.",
                ),
            ),
        ])
    }
}

fn script_json(script: &SkillScript) -> Json {
    Json::object(vec![
        ("name", Json::string(&script.name)),
        ("path", Json::string(&script.path)),
        ("tool", Json::string(&script.tool_name)),
        ("class", Json::string(script.class.as_str())),
        ("interpreter", Json::from(script.interpreter.clone())),
        ("description", Json::from(script.description.clone())),
    ])
}

fn file_json(file: &SkillFile) -> Json {
    let (encoding, content) = match &file.content {
        FileContent::Text(text) => ("utf-8", text.clone()),
        FileContent::Hex(hex) => ("hex", hex.clone()),
    };
    Json::object(vec![
        ("path", Json::string(&file.path)),
        ("size", Json::from(file.size)),
        ("sha256", Json::string(&file.sha256)),
        ("encoding", Json::string(encoding)),
        ("content", Json::string(content)),
    ])
}
