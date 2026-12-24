use std::cell::Cell;

use crate::json::Json;
use crate::provider::deepseek;
use crate::provider::request::AttemptError;
use crate::provider::routing::RouteDecision;
use crate::provider::types::ModelMetadata;

use super::{Router, UpstreamSuccess};

impl Router {
    /// One bounded retry per model after a silent HTTP-200 failure. The
    /// empty-content shape rotates the provider session before retrying so
    /// the model cannot loop on the same poisoned session.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn proxy_attempt_model(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        stream: bool,
        body: &Json,
        secret: Option<&str>,
        requested_max_tokens: u32,
        persistent: bool,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
        emitted: &Cell<bool>,
        emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<UpstreamSuccess, AttemptError> {
        let mut retries = 0u32;
        loop {
            match self.proxy_attempt(
                run_id,
                decision,
                model,
                stream,
                body,
                secret,
                requested_max_tokens,
                persistent,
                cancel.clone(),
                emitted,
                emit,
            ) {
                Ok(upstream) => return Ok(upstream),
                Err(error) => {
                    let Some(kind) = deepseek::silent_kind_from_message(&error.message) else {
                        return Err(error);
                    };
                    if kind.fresh_session_needed() {
                        self.context.bump_session_epoch(run_id);
                    }
                    if retries >= deepseek::MAX_SILENT_RETRIES {
                        return Err(error);
                    }
                    retries += 1;
                }
            }
        }
    }
}
