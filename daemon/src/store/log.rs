//! Append-only in-memory record snapshots. Records are stored once as shared
//! values; reads clone the chunk header under the append lock and materialize
//! their own copy outside it, so a slow read cannot block an append.

use std::collections::HashMap;
use std::sync::Arc;

use crate::json::Json;

const CHUNK_RECORDS: usize = 64;

#[derive(Default)]
pub(super) struct RecordLog {
    chunks: Vec<Arc<Vec<Arc<Json>>>>,
    by_run: HashMap<String, Vec<Arc<Json>>>,
}

impl RecordLog {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn push(&mut self, record: &Json) {
        let record = Arc::new(record.clone());
        if let Some(run_id) = record.get("run_id").and_then(Json::as_str) {
            self.by_run
                .entry(run_id.to_string())
                .or_default()
                .push(Arc::clone(&record));
        }
        self.push_chunk(record);
    }

    fn push_chunk(&mut self, record: Arc<Json>) {
        match self.chunks.last() {
            Some(last) if last.len() < CHUNK_RECORDS => {
                let mut next = Vec::with_capacity(last.len() + 1);
                next.extend(last.iter().cloned());
                next.push(record);
                if let Some(slot) = self.chunks.last_mut() {
                    *slot = Arc::new(next);
                }
            }
            _ => self.chunks.push(Arc::new(vec![record])),
        }
    }

    pub(super) fn snapshot(&self) -> Vec<Arc<Vec<Arc<Json>>>> {
        self.chunks.clone()
    }

    pub(super) fn run_snapshot(&self, run_id: &str) -> Vec<Arc<Json>> {
        self.by_run.get(run_id).cloned().unwrap_or_default()
    }
}

pub(super) fn materialize(chunks: Vec<Arc<Vec<Arc<Json>>>>) -> Vec<Json> {
    let mut records = Vec::new();
    for chunk in chunks {
        for record in chunk.iter() {
            records.push((**record).clone());
        }
    }
    records
}

pub(super) fn materialize_run(records: Vec<Arc<Json>>) -> Vec<Json> {
    records
        .into_iter()
        .map(|record| (*record).clone())
        .collect()
}
