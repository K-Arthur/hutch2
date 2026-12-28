//! Folder moves that must happen together (install, update, roll back,
//! remove) are written to a journal first and carried out one rename at a
//! time, recording progress after each. If Hutch stops part way, the journal
//! says exactly which moves happened, so recovery can finish the operation or
//! undo it; nothing is ever left half-copied, because each step is a rename.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};

use super::managed::{self, Entry};

#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    pub op: String,
    pub kind: String,
    pub id: String,
    pub moves: Vec<(PathBuf, PathBuf)>,
    pub done: usize,
    /// The managed record to save once every move is done; `None` removes it.
    pub record: Option<Entry>,
}

fn file(app_data: &Path, op: &str) -> PathBuf {
    managed::journal_dir(app_data).join(format!("{op}.json"))
}

impl Journal {
    fn to_json(&self) -> Json {
        let moves = self
            .moves
            .iter()
            .map(|(from, to)| {
                Json::Array(vec![
                    Json::string(from.to_string_lossy()),
                    Json::string(to.to_string_lossy()),
                ])
            })
            .collect();
        Json::object(vec![
            ("op", Json::string(&self.op)),
            ("kind", Json::string(&self.kind)),
            ("id", Json::string(&self.id)),
            ("moves", Json::Array(moves)),
            ("done", Json::from(self.done)),
            (
                "record",
                self.record
                    .as_ref()
                    .map(Entry::to_json)
                    .unwrap_or(Json::Null),
            ),
        ])
    }

    fn from_json(value: &Json) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_string);
        let moves = value
            .get("moves")?
            .as_array()?
            .iter()
            .filter_map(|pair| {
                let pair = pair.as_array()?;
                Some((
                    PathBuf::from(pair.first()?.as_str()?),
                    PathBuf::from(pair.get(1)?.as_str()?),
                ))
            })
            .collect();
        let record = match value.get("record") {
            Some(Json::Null) | None => None,
            Some(item) => Some(super::managed::entry_from_json(item)?),
        };
        Some(Self {
            op: text("op")?,
            kind: text("kind")?,
            id: text("id")?,
            moves,
            done: value.get("done").and_then(Json::as_u64).unwrap_or(0) as usize,
            record,
        })
    }

    pub fn save(&self, app_data: &Path) -> Result<(), String> {
        crate::supervisor::paths::write_atomic(
            &file(app_data, &self.op),
            &self.to_json().to_string(),
        )
        .map_err(|error| format!("cannot write the skill journal: {error}"))
    }

    fn clear(&self, app_data: &Path) -> Result<(), String> {
        match std::fs::remove_file(file(app_data, &self.op)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("cannot clear the skill journal: {e}")),
        }
    }

    /// Carry out the remaining moves, then the record change.
    pub fn run(mut self, app_data: &Path) -> Result<(), String> {
        self.save(app_data)?;
        while self.done < self.moves.len() {
            let (from, to) = &self.moves[self.done];
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot prepare a move: {e}"))?;
            }
            std::fs::rename(from, to)
                .map_err(|e| format!("cannot move {} to {}: {e}", from.display(), to.display()))?;
            self.done += 1;
            self.save(app_data)?;
        }
        let mut entries = managed::load(app_data)?;
        match &self.record {
            Some(entry) => {
                entries.insert(entry.id.clone(), entry.clone());
            }
            None => {
                entries.remove(&self.id);
            }
        }
        managed::save(app_data, &entries)?;
        self.clear(app_data)
    }

    /// Undo the moves already made, newest first, and drop the journal.
    pub fn undo(mut self, app_data: &Path) -> Result<(), String> {
        while self.done > 0 {
            let (from, to) = &self.moves[self.done - 1];
            if to.exists() {
                std::fs::rename(to, from)
                    .map_err(|e| format!("cannot move {} back: {e}", to.display()))?;
            }
            self.done -= 1;
            self.save(app_data)?;
        }
        self.clear(app_data)
    }
}

/// Operations that did not finish.
pub fn pending(app_data: &Path) -> Result<Vec<Journal>, String> {
    let dir = managed::journal_dir(app_data);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("cannot read the skill journal: {e}")),
    };
    let mut journals = Vec::new();
    for entry in entries.flatten() {
        let text = std::fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
        let value = json::parse(&text).map_err(|e| format!("skill journal is corrupt: {e}"))?;
        journals.push(Journal::from_json(&value).ok_or("skill journal is unreadable")?);
    }
    journals.sort_by(|a, b| a.op.cmp(&b.op));
    Ok(journals)
}

pub fn summary(journal: &Journal) -> Json {
    Json::object(vec![
        ("op", Json::string(&journal.op)),
        ("kind", Json::string(&journal.kind)),
        ("id", Json::string(&journal.id)),
        ("moves_done", Json::from(journal.done)),
        ("moves_total", Json::from(journal.moves.len())),
    ])
}
