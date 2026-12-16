//! Approval-gated skill creation and skill/memory edits. Proposals are
//! validated and stored only in the transcript store; nothing reaches the
//! live skills or memory folders until an S1.6 approval is decided.

pub mod apply;
mod apply_record;
mod apply_skill;
pub mod diff;
pub mod draft;
mod draft_edit;
mod draft_record;
pub mod error;
pub mod records;
pub mod request;
mod request_fields;
pub mod run_type;

pub use error::ProposalError;
