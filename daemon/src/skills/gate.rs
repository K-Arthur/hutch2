use crate::json::Json;
use crate::store::Store;
use crate::time::now_rfc3339;

use super::model::Skill;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateStatus {
    pub passed: bool,
    pub accepted_digest: Option<String>,
    pub accepted_at: Option<String>,
}

impl GateStatus {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("passed", Json::from(self.passed)),
            ("accepted_digest", Json::from(self.accepted_digest.clone())),
            ("accepted_at", Json::from(self.accepted_at.clone())),
        ])
    }
}

pub fn gate_status(store: &Store, skill: &Skill) -> Result<GateStatus, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    let mut latest: Option<(String, String)> = None;
    for record in &records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped") {
            continue;
        }
        if record.get("source").and_then(Json::as_str) != Some("hutch:skills") {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        if raw.get("event").and_then(Json::as_str) != Some("gate_passed") {
            continue;
        }
        if raw.get("skill_id").and_then(Json::as_str) != Some(skill.id.as_str()) {
            continue;
        }
        let Some(digest) = raw.get("digest").and_then(Json::as_str) else {
            continue;
        };
        let accepted_at = raw
            .get("accepted_at")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string();
        latest = Some((digest.to_string(), accepted_at));
    }
    Ok(match latest {
        Some((digest, accepted_at)) if digest == skill.digest => GateStatus {
            passed: true,
            accepted_digest: Some(digest),
            accepted_at: Some(accepted_at),
        },
        Some((digest, accepted_at)) => GateStatus {
            passed: false,
            accepted_digest: Some(digest),
            accepted_at: Some(accepted_at),
        },
        None => GateStatus {
            passed: false,
            accepted_digest: None,
            accepted_at: None,
        },
    })
}

pub fn pass_gate(store: &Store, skill: &Skill, digest: &str) -> Result<GateStatus, String> {
    if digest != skill.digest {
        return Err(format!(
            "skill {} digest mismatch: shown {digest}, current {}",
            skill.id, skill.digest
        ));
    }
    let current = gate_status(store, skill)?;
    if current.passed {
        return Ok(current);
    }
    let now = now_rfc3339();
    let files = skill
        .files
        .iter()
        .map(|file| {
            Json::object(vec![
                ("path", Json::string(&file.path)),
                ("size", Json::from(file.size)),
                ("sha256", Json::string(&file.sha256)),
            ])
        })
        .collect();
    let raw = Json::object(vec![
        ("event", Json::string("gate_passed")),
        ("skill_id", Json::string(&skill.id)),
        ("name", Json::string(&skill.name)),
        ("digest", Json::string(&skill.digest)),
        (
            "instructions_sha256",
            Json::string(&skill.instructions_sha256),
        ),
        ("web_search", Json::from(skill.web_search)),
        ("accepted_at", Json::string(&now)),
        ("files", Json::Array(files)),
    ]);
    store
        .append_session_unmapped(
            &format!("skill-gate:{}", skill.id),
            "hutch:skills",
            "skill first-use gate passed",
            raw,
        )
        .map_err(|error| error.to_string())?;
    Ok(GateStatus {
        passed: true,
        accepted_digest: Some(skill.digest.clone()),
        accepted_at: Some(now),
    })
}

pub fn record_refusal(
    store: &Store,
    run_id: Option<&str>,
    skill_id: &str,
    script: Option<&str>,
    reason: &str,
) {
    let raw = Json::object(vec![
        ("event", Json::string("refused")),
        ("skill_id", Json::string(skill_id)),
        ("script", Json::from(script.map(str::to_string))),
        ("reason", Json::string(reason)),
    ]);
    if let Some(run_id) = run_id {
        let _ = store.append_unmapped(run_id, "hutch:skills", reason, raw);
    } else {
        let _ = store.append_session_unmapped(
            &format!("skill:{skill_id}"),
            "hutch:skills",
            reason,
            raw,
        );
    }
}
