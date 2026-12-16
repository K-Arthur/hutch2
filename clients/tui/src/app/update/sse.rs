use crate::app::App;

impl App {
    pub(super) fn apply_sse_error(&mut self, run_id: String, message: String) {
        if self
            .current_run
            .as_ref()
            .is_some_and(|run| run.id == run_id)
        {
            self.stream_error = Some(message);
        }
    }
}
