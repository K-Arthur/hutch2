//! What Settings · Computer use shows: the daemon's own answers, kept as
//! they came, and which agent's access is on screen.

use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct ComputerView {
    pub diagnostics: Option<Value>,
    pub sessions: Option<Value>,
    pub access: Option<Value>,
    /// The agent whose access is shown: an index into the configured bots.
    pub agent_index: usize,
    pub error: Option<String>,
    /// When a check that was still running was read, so it is read again
    /// three seconds later; `None` once no check is running.
    pub checking_since_ms: Option<u64>,
}
