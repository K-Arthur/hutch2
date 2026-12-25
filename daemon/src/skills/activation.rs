//! On-demand skill activation and reference reads with per-run budgets.
//!
//! Prompt injection carries only a catalog; `activate` loads a skill body after
//! verifying the digest, first-use gate and bot grant. `read_reference` opens
//! one `references/` or `assets/` text file on demand with explicit caps.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::Json;
use crate::store::Store;

use super::gate::gate_status;
use super::layer::bot_has_skill;
use super::limits::validate_path;
use super::loader::{load_skill, read_skill_bytes};
use super::model::Skill;

pub const MAX_ACTIVE_SKILLS: usize = 3;
pub const MAX_INSTRUCTIONS_BYTES: usize = 32 * 1024;
pub const MAX_BODY_PER_TURN: usize = 1;
pub const MAX_READ_BYTES: usize = 32 * 1024;
pub const MAX_READS_PER_TURN: usize = 4;
pub const MAX_READ_BYTES_PER_RUN: usize = 64 * 1024;

#[derive(Clone, Debug, Default)]
pub struct SkillSession {
    active: BTreeMap<String, String>,
    instructions_bytes: usize,
    bodies_this_turn: usize,
    reads_this_turn: usize,
    reads_run: usize,
    bytes_read_run: usize,
    turn: u64,
}

#[derive(Clone, Debug)]
pub struct ActiveSkill {
    pub id: String,
    pub name: String,
    pub digest: String,
    pub source: &'static str,
    pub instructions: String,
    pub bytes: usize,
}

#[derive(Clone, Debug)]
pub struct ReferenceRead {
    pub skill_id: String,
    pub path: String,
    pub sha256: String,
    pub text: String,
    pub bytes: usize,
    pub truncated: bool,
}

impl ReferenceRead {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("skill_id", Json::string(&self.skill_id)),
            ("path", Json::string(&self.path)),
            ("sha256", Json::string(&self.sha256)),
            ("text", Json::string(&self.text)),
            ("bytes", Json::from(self.bytes)),
            ("truncated", Json::from(self.truncated)),
        ])
    }
}

impl ActiveSkill {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("digest", Json::string(&self.digest)),
            ("source", Json::string(self.source)),
            ("instructions", Json::string(&self.instructions)),
            ("bytes", Json::from(self.bytes)),
        ])
    }
}

impl SkillSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn turn(&self) -> u64 {
        self.turn
    }

    /// Advance the turn, resetting per-turn budgets while keeping run totals.
    pub fn next_turn(&mut self) {
        self.turn += 1;
        self.bodies_this_turn = 0;
        self.reads_this_turn = 0;
    }

    pub fn active_ids(&self) -> Vec<&str> {
        self.active.keys().map(String::as_str).collect()
    }

    pub fn activate(
        &mut self,
        app_data: &Path,
        store: &Store,
        bot_id: Option<&str>,
        skill_id: &str,
    ) -> Result<ActiveSkill, String> {
        let skill = checked_skill(app_data, store, bot_id, skill_id)?;
        if let Some(digest) = self.active.get(&skill.id) {
            if digest == &skill.digest {
                return Ok(active_skill(&skill));
            }
            return Err(format!(
                "skill_budget_exceeded: skill {} changed digest after activation",
                skill.id
            ));
        }
        self.charge_body(&skill)?;
        self.active.insert(skill.id.clone(), skill.digest.clone());
        self.bodies_this_turn += 1;
        self.instructions_bytes += skill.instructions.len();
        Ok(active_skill(&skill))
    }

    pub fn activate_for_run(
        &mut self,
        app_data: &Path,
        store: &Store,
        run_id: &str,
        skill_id: &str,
    ) -> Result<ActiveSkill, String> {
        let bot_id = run_bot(store, run_id)?;
        let active = self.activate(app_data, store, Some(&bot_id), skill_id)?;
        record_event(
            store,
            Some(run_id),
            Json::object(vec![
                ("event", Json::string("skill_activated")),
                ("skill_id", Json::string(&active.id)),
                ("digest", Json::string(&active.digest)),
                ("bytes", Json::from(active.bytes)),
            ]),
        );
        Ok(active)
    }

    fn charge_body(&mut self, skill: &Skill) -> Result<(), String> {
        if self.bodies_this_turn >= MAX_BODY_PER_TURN {
            return Err(
                "skill_budget_exceeded: one skill body per turn; call next_turn first".to_string(),
            );
        }
        if self.active.len() >= MAX_ACTIVE_SKILLS {
            return Err(format!(
                "skill_budget_exceeded: at most {MAX_ACTIVE_SKILLS} active skill bodies per run"
            ));
        }
        let total = self
            .instructions_bytes
            .saturating_add(skill.instructions.len());
        if skill.instructions.len() > MAX_INSTRUCTIONS_BYTES || total > MAX_INSTRUCTIONS_BYTES {
            return Err(format!(
                "skill_budget_exceeded: skill {} instructions exceed the 32 KiB run budget; pick a narrower skill or reference",
                skill.id
            ));
        }
        Ok(())
    }

    pub fn read_reference(
        &mut self,
        app_data: &Path,
        store: &Store,
        bot_id: Option<&str>,
        skill_id: &str,
        path: &str,
    ) -> Result<ReferenceRead, String> {
        let skill = checked_skill(app_data, store, bot_id, skill_id)?;
        if !(path.starts_with("references/") || path.starts_with("assets/")) {
            return Err(format!(
                "skill_path_refused: {path} is outside references/ and assets/"
            ));
        }
        validate_path(path).map_err(|error| format!("skill_path_refused: {error}"))?;
        if !skill.files.iter().any(|file| file.path == path) {
            return Err(format!(
                "skill_path_refused: {path} is not a listed file of skill {skill_id}"
            ));
        }
        let bytes = read_skill_bytes(&skill, path)?;
        let text = String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.contains('\0'))
            .ok_or_else(|| {
                format!(
                    "skill_binary_refused: {path} is binary (sha256 {}); references must be UTF-8 text",
                    file_sha(&skill, path)
                )
            })?;
        self.charge_read(&text)?;
        let (text, truncated, kept) = cap_read(text, self);
        self.reads_this_turn += 1;
        self.reads_run += 1;
        self.bytes_read_run += kept;
        Ok(ReferenceRead {
            skill_id: skill.id.clone(),
            path: path.to_string(),
            sha256: file_sha(&skill, path),
            text,
            bytes: kept,
            truncated,
        })
    }

    pub fn read_reference_for_run(
        &mut self,
        app_data: &Path,
        store: &Store,
        run_id: &str,
        skill_id: &str,
        path: &str,
    ) -> Result<ReferenceRead, String> {
        let bot_id = run_bot(store, run_id)?;
        let read = self.read_reference(app_data, store, Some(&bot_id), skill_id, path)?;
        record_event(
            store,
            Some(run_id),
            Json::object(vec![
                ("event", Json::string("skill_reference_read")),
                ("skill_id", Json::string(&read.skill_id)),
                ("path", Json::string(&read.path)),
                ("bytes", Json::from(read.bytes)),
                ("truncated", Json::from(read.truncated)),
            ]),
        );
        Ok(read)
    }

    fn charge_read(&self, text: &str) -> Result<(), String> {
        if self.reads_this_turn >= MAX_READS_PER_TURN {
            return Err(format!(
                "skill_budget_exceeded: at most {MAX_READS_PER_TURN} reference reads per turn; narrow the request"
            ));
        }
        if self.bytes_read_run >= MAX_READ_BYTES_PER_RUN {
            return Err(format!(
                "skill_budget_exceeded: run reference budget ({MAX_READ_BYTES_PER_RUN} bytes) reached; narrow the request"
            ));
        }
        if text.is_empty() {
            return Ok(());
        }
        let remaining = MAX_READ_BYTES_PER_RUN - self.bytes_read_run;
        if remaining == 0 {
            return Err(
                "skill_budget_exceeded: run reference budget reached; narrow the request"
                    .to_string(),
            );
        }
        Ok(())
    }
}

fn cap_read(text: String, session: &SkillSession) -> (String, bool, usize) {
    let remaining = MAX_READ_BYTES_PER_RUN.saturating_sub(session.bytes_read_run);
    let limit = MAX_READ_BYTES.min(remaining);
    if text.len() <= limit {
        return (text.clone(), false, text.len());
    }
    let mut cut = limit;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let kept = cut;
    let mut out = text[..cut].to_string();
    out.push_str(&format!(
        "\n[truncated: kept={} of {} bytes]",
        kept,
        text.len()
    ));
    (out, true, kept)
}

fn checked_skill(
    app_data: &Path,
    store: &Store,
    bot_id: Option<&str>,
    skill_id: &str,
) -> Result<Skill, String> {
    let skill = load_skill(app_data, skill_id)?;
    if !skill.enabled {
        return Err(format!("skill_disabled: skill {skill_id} is disabled"));
    }
    if let Some(bot_id) = bot_id {
        let bot = crate::bots::config::load_optional(app_data, bot_id)
            .map_err(|error| format!("bot config: {error}"))?
            .ok_or_else(|| format!("unknown bot {bot_id}"))?;
        if !bot_has_skill(&bot.tools, skill_id) {
            return Err(format!(
                "skill_denied: bot {bot_id} has no skill.{skill_id} grant"
            ));
        }
    }
    let status = gate_status(store, &skill)?;
    if !status.passed {
        return Err(format!(
            "skill {} first-use gate has not been passed for digest {}",
            skill.id, skill.digest
        ));
    }
    Ok(skill)
}

fn run_bot(store: &Store, run_id: &str) -> Result<String, String> {
    let detail = store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
    Ok(detail.run.bot_id)
}

fn active_skill(skill: &Skill) -> ActiveSkill {
    ActiveSkill {
        id: skill.id.clone(),
        name: skill.name.clone(),
        digest: skill.digest.clone(),
        source: skill.source.as_str(),
        instructions: skill.instructions.clone(),
        bytes: skill.instructions.len(),
    }
}

fn file_sha(skill: &Skill, path: &str) -> String {
    skill
        .files
        .iter()
        .find(|file| file.path == path)
        .map(|file| file.sha256.clone())
        .unwrap_or_default()
}

fn record_event(store: &Store, run_id: Option<&str>, raw: Json) {
    if let Some(run_id) = run_id
        && !crate::policy::carve_out::is_private_run_id(run_id)
    {
        let _ = store.append_unmapped(run_id, "hutch:skills", "skill activation", raw);
    }
}
