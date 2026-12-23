//! Read entry points over the maintained store state and record snapshots.
//! Each read costs the answer it returns, never the whole transcript, and
//! materializes its snapshot outside the append lock.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;

use crate::json::Json;

use super::index;
use super::log;
use super::read::{self, RunDetail, RunView};
use super::rollup::{self, Rollup, RollupSet};
use super::spend::SpendAggregation;
use super::{Inner, Store, StoreError};

impl Store {
    /// Ingest records appended by another store handle before answering.
    /// Only complete new lines are read from the last offset, so this costs
    /// what changed rather than the whole transcript.
    pub(super) fn sync_tail(&self, inner: &mut Inner) -> Result<(), StoreError> {
        let length = inner
            .file
            .metadata()
            .map_err(|source| StoreError::Io {
                context: format!("stat {}", self.path().display()),
                source,
            })?
            .len();
        if length <= inner.read_offset {
            return Ok(());
        }
        inner
            .file
            .seek(SeekFrom::Start(inner.read_offset))
            .map_err(|source| StoreError::Io {
                context: format!("seek {}", self.path().display()),
                source,
            })?;
        let mut buffer = Vec::new();
        inner
            .file
            .read_to_end(&mut buffer)
            .map_err(|source| StoreError::Io {
                context: format!("read {}", self.path().display()),
                source,
            })?;
        let Some(last_newline) = buffer.iter().rposition(|byte| *byte == b'\n') else {
            return Ok(());
        };
        let complete = &buffer[..=last_newline];
        let text = std::str::from_utf8(complete).map_err(|error| StoreError::Io {
            context: format!("read {}", self.path().display()),
            source: io::Error::new(io::ErrorKind::InvalidData, error),
        })?;
        index::ingest_lines(inner, text)?;
        inner.read_offset += complete.len() as u64;
        Ok(())
    }

    /// All stored records in append order. The chunk snapshot is taken under
    /// the lock and materialized afterwards; callers that need one run should
    /// prefer `run_records`.
    pub fn records(&self) -> Result<Vec<Json>, StoreError> {
        let chunks = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            inner.records.snapshot()
        };
        Ok(log::materialize(chunks))
    }

    /// Shared handles to every stored record in append order. Useful for
    /// read-only boot replays that can inspect records without cloning them.
    pub(crate) fn records_shared(&self) -> Result<Vec<Arc<Json>>, StoreError> {
        let chunks = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            inner.records.snapshot()
        };
        Ok(log::flatten(chunks))
    }

    /// Records belonging to one run in store order, cloned outside the lock.
    pub(crate) fn run_records(&self, run_id: &str) -> Result<Vec<Json>, StoreError> {
        let snapshot = {
            let mut inner = self.lock();
            self.sync_tail(&mut inner)?;
            inner.records.run_snapshot(run_id)
        };
        Ok(log::materialize_run(snapshot))
    }

    /// All run views newest first, from the maintained run index.
    pub fn runs(&self) -> Result<Vec<RunView>, StoreError> {
        self.runs_page_inner(None, None)
    }

    /// Bounded run list for the C1 route: newest first, optional state filter,
    /// stopping at `limit` views instead of cloning every run.
    pub fn runs_page(&self, state: Option<&str>, limit: usize) -> Result<Vec<RunView>, StoreError> {
        self.runs_page_inner(state, Some(limit))
    }

    fn runs_page_inner(
        &self,
        state: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<RunView>, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.run_index.page(state, limit))
    }

    /// One run's detail, projected from only that run's records.
    pub fn run(&self, run_id: &str) -> Result<Option<RunDetail>, StoreError> {
        let records = self.run_records(run_id)?;
        Ok(read::project_run(&records, run_id))
    }

    /// Maintained spend aggregation over all budget ticks.
    pub fn spend(&self) -> Result<SpendAggregation, StoreError> {
        let mut inner = self.lock();
        self.sync_tail(&mut inner)?;
        Ok(inner.spend.snapshot())
    }

    /// Rollups over all stored cost records.
    pub fn rollups(&self) -> Result<RollupSet, StoreError> {
        let records = self.records()?;
        Ok(rollup::rollups(&records))
    }

    /// Rollup for one run, if that run has a rollup entry.
    pub fn rollup_for_run(&self, run_id: &str) -> Result<Option<Rollup>, StoreError> {
        Ok(self
            .rollups()?
            .runs
            .into_iter()
            .find(|rollup| rollup.scope_id == run_id))
    }
}
