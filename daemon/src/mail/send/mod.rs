//! Approval-bound email sending with an idempotent send ledger. A draft
//! request freezes an immutable snapshot, parks a policy approval, and only
//! an exact `approve_once` decision executes the stored snapshot once.

mod execute;
mod finalize;
mod lifecycle;
mod park;
mod record;

pub use lifecycle::{cancel_account, on_approval_decided, process_approval, reconcile, resume};
pub use park::request_send;

pub(crate) use finalize::definite_failure;
pub(crate) use lifecycle::{outgoing_for, validate_account};
