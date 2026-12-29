//! Persisted session discovery index plus its transcript-store mirror.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::json::{self, Json};
use crate::store::Store;

use super::super::error::CodingError;
use super::{SOURCE, SessionRecord};

const INDEX_VERSION: &str = crate::versions::CODING_SESSION_INDEX_VERSION;

pub struct SessionIndex {
    path: PathBuf,
    records: Mutex<Vec<SessionRecord>>,
}

impl SessionIndex {
    pub fn open(app_data: &Path, store: &Store) -> Self {
        let path = app_data.join("coding").join("sessions.json");
        let mut records = load_file(&path);
        merge_store_records(&mut records, store);
        let index = Self {
            path,
            records: Mutex::new(records),
        };
        let _ = index.persist();
        index
    }

    pub fn insert(&self, record: SessionRecord, store: &Store) -> Result<(), CodingError> {
        {
            let mut records = lock(&self.records);
            if let Some(existing) = records
                .iter_mut()
                .find(|item| item.session_id == record.session_id)
            {
                *existing = record.clone();
            } else {
                records.push(record.clone());
            }
        }
        self.persist()?;
        mirror_store(store, &record);
        Ok(())
    }

    pub fn get(&self, session_id: &str) -> Option<SessionRecord> {
        lock(&self.records)
            .iter()
            .find(|record| record.session_id == session_id)
            .cloned()
    }

    pub fn list(&self) -> Vec<SessionRecord> {
        let mut records = lock(&self.records).clone();
        records.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        records
    }

    pub fn update<F>(
        &self,
        session_id: &str,
        store: &Store,
        change: F,
    ) -> Result<SessionRecord, CodingError>
    where
        F: FnOnce(&mut SessionRecord),
    {
        let updated = {
            let mut records = lock(&self.records);
            let record = records
                .iter_mut()
                .find(|item| item.session_id == session_id)
                .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
            change(record);
            record.updated_at = crate::time::now_rfc3339();
            record.clone()
        };
        self.persist()?;
        mirror_store(store, &updated);
        Ok(updated)
    }

    fn persist(&self) -> Result<(), CodingError> {
        let records = lock(&self.records).clone();
        let document = Json::object(vec![
            ("schema_version", Json::string(INDEX_VERSION)),
            (
                "sessions",
                Json::Array(records.iter().map(SessionRecord::to_json).collect()),
            ),
        ]);
        let text = format!("{document}\n");
        crate::supervisor::paths::write_atomic(&self.path, &text).map_err(|error| {
            CodingError::backend(format!("cannot persist coding sessions: {error}"))
        })
    }
}

fn load_file(path: &Path) -> Vec<SessionRecord> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = json::parse(&text) else {
        return Vec::new();
    };
    value
        .get("sessions")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(SessionRecord::from_json).collect())
        .unwrap_or_default()
}

fn merge_store_records(records: &mut Vec<SessionRecord>, store: &Store) {
    let Ok(all) = store.records() else {
        return;
    };
    for record in all {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some(SOURCE)
        {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        if raw.get("record_kind").and_then(Json::as_str) != Some("coding_session") {
            continue;
        }
        let Some(session) = raw.get("session").and_then(SessionRecord::from_json) else {
            continue;
        };
        match records
            .iter_mut()
            .find(|item| item.session_id == session.session_id)
        {
            Some(existing) => {
                if session.updated_at >= existing.updated_at {
                    *existing = session;
                }
            }
            None => records.push(session),
        }
    }
}

fn mirror_store(store: &Store, record: &SessionRecord) {
    let raw = Json::object(vec![
        ("record_kind", Json::string("coding_session")),
        ("session", record.to_json()),
    ]);
    let _ =
        store.append_session_unmapped(&record.session_id, SOURCE, "coding session metadata", raw);
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
