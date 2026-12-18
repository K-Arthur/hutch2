//! Approval projection from transcript records.
//!
//! `project_approvals` remains the pure function used by callers that already
//! hold a record slice (morning brief, digest). The policy queue reads the
//! same projection maintained incrementally by the store as records append.

mod index;

use crate::json::Json;

use super::queue::Approval;

pub(crate) use index::ApprovalIndex;

pub fn project_approvals(records: &[Json], now: &str) -> Vec<Approval> {
    let mut index = ApprovalIndex::default();
    for record in records {
        index.observe(record);
    }
    index.all(None, now)
}
