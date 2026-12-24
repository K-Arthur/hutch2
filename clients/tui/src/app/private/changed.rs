use crate::app::App;

impl App {
    /// Whether a state event says something the run does not already show: a new
    /// state, or a new pending approval, or the same one after a read of the run
    /// failed (the timeline never learned it). The daemon sends the state when the
    /// stream opens, which repeats what the run was created with, and each refresh
    /// is a full read of the run plus the work lists.
    pub(super) fn private_state_changed(&self, value: &serde_json::Value) -> bool {
        let Some(run) = &self.private.run else {
            return false;
        };
        let new_state = value
            .get("state")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|state| !state.is_empty() && state != run.state);
        let new_approval = match value.get("pending_approval_id") {
            Some(serde_json::Value::String(id)) => {
                run.pending_approval_id.as_deref() != Some(id.as_str())
            }
            _ => false,
        };
        new_state || new_approval || self.private.read_failed
    }
}
