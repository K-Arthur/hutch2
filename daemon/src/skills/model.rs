use std::path::PathBuf;

use hutch_policy::ActionClass;

use crate::json::Json;

use super::gate::GateStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillSource {
    Workspace,
    User,
    AppData,
    Builtin,
}

impl SkillSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::User => "user",
            Self::AppData => "app-data",
            Self::Builtin => "builtin",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub id: String,
    pub path: PathBuf,
    pub source: SkillSource,
    pub enabled: bool,
    pub name: String,
    pub description: Option<String>,
    pub when_to_use: Option<String>,
    pub version: Option<String>,
    pub triggers: Vec<String>,
    pub required_mcps: Vec<String>,
    pub preferred_capabilities: Vec<String>,
    pub autonomy_defaults: Option<Json>,
    pub instructions: String,
    pub declared_tools: Vec<String>,
    /// What the skill asks for (`permissions`); informational, grants nothing.
    pub requested_permissions: Vec<String>,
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

/// Metadata for one file in a skill folder. Contents are read on demand
/// (`loader::read_skill_bytes`) so the loader never keeps references or scripts
/// in memory during catalog/prompt paths.
#[derive(Clone, Debug)]
pub struct SkillFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

impl Skill {
    pub fn script(&self, name: &str) -> Option<&SkillScript> {
        self.scripts.iter().find(|script| script.name == name)
    }

    pub fn summary_json(&self, gate: &GateStatus) -> Json {
        Json::object(self.base_fields(gate))
    }

    fn base_fields(&self, gate: &GateStatus) -> Vec<(&'static str, Json)> {
        vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("description", Json::from(self.description.clone())),
            ("when_to_use", Json::from(self.when_to_use.clone())),
            ("version", Json::from(self.version.clone())),
            (
                "triggers",
                Json::Array(self.triggers.iter().map(Json::string).collect()),
            ),
            (
                "required_mcps",
                Json::Array(self.required_mcps.iter().map(Json::string).collect()),
            ),
            (
                "preferred_capabilities",
                Json::Array(
                    self.preferred_capabilities
                        .iter()
                        .map(Json::string)
                        .collect(),
                ),
            ),
            (
                "autonomy_defaults",
                self.autonomy_defaults.clone().unwrap_or(Json::Null),
            ),
            ("path", Json::string(self.path.to_string_lossy())),
            ("source", Json::string(self.source.as_str())),
            ("enabled", Json::from(self.enabled)),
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
        ]
    }

    pub fn full_json(&self, gate: &GateStatus) -> Json {
        let mut fields = self.base_fields(gate);
        fields.extend([
            ("instructions", Json::string(&self.instructions)),
            (
                "instructions_sha256",
                Json::string(&self.instructions_sha256),
            ),
            (
                "contents",
                Json::Array(
                    self.files
                        .iter()
                        .map(|file| file_json(self, file))
                        .collect(),
                ),
            ),
            (
                "note",
                Json::string(
                    "Full folder contents are shown here. The skill cannot run until its first-use gate is passed for this digest.",
                ),
            ),
        ]);
        Json::object(fields)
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

fn file_json(skill: &Skill, file: &SkillFile) -> Json {
    let (encoding, content) = match super::loader::read_skill_bytes(skill, &file.path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => ("utf-8", text),
            Err(error) => ("hex", super::limits::hex_encode(error.as_bytes())),
        },
        Err(error) => ("error", error),
    };
    Json::object(vec![
        ("path", Json::string(&file.path)),
        ("size", Json::from(file.size)),
        ("sha256", Json::string(&file.sha256)),
        ("encoding", Json::string(encoding)),
        ("content", Json::string(content)),
    ])
}
