use crate::provider::deepseek::{self, CompletionContext};
use crate::provider::prompt;
use crate::provider::request::{self, AttemptError};
use crate::provider::routing::{RouteDecision, RunRequest};
use crate::provider::types::ModelMetadata;

use super::record::SuccessInput;
use super::{Router, RunOutcome, redact_error};

impl Router {
    /// One bounded silent-completion retry per model on the direct path.
    pub(super) fn attempt_with_silent_retries(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        request: &RunRequest,
        secret: Option<&str>,
        index: u32,
    ) -> Result<RunOutcome, AttemptError> {
        let mut retries = 0u32;
        loop {
            match self.attempt(run_id, decision, model, request, secret, index) {
                Ok(outcome) => return Ok(outcome),
                Err(error) => {
                    let is_silent = deepseek::silent_kind_from_message(&error.message).is_some();
                    if !is_silent || retries >= deepseek::MAX_SILENT_RETRIES {
                        return Err(error);
                    }
                    retries += 1;
                }
            }
        }
    }

    fn attempt(
        &self,
        run_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        request: &RunRequest,
        secret: Option<&str>,
        index: u32,
    ) -> Result<RunOutcome, AttemptError> {
        let assembly = prompt::assemble(request);
        let mechanism = prompt::cache_mechanism(decision.provider.provider.kind, model);
        let mut http_request = request::build_request(
            &decision.provider.provider,
            model,
            request,
            decision.variant.as_deref(),
            &decision.routing,
            secret,
            &assembly,
        )
        .map_err(AttemptError::other)?;
        http_request
            .headers
            .extend(crate::provider::directory::request_headers(
                &decision.provider.provider,
                run_id,
            ));
        let answer = request::send_attempt(
            self.transport.as_ref(),
            &http_request,
            &decision.provider.provider,
        )
        .map_err(|error| redact_error(error, secret))?;
        let context = CompletionContext {
            has_tools: request.needs.tools,
            after_tool_result: false,
        };
        if let Some(kind) = deepseek::detect_silent(&answer, &context) {
            return Err(deepseek::silent_attempt_error(kind));
        }
        let pricing = self.resolve_pricing(decision, model, &answer);
        self.record_success(SuccessInput {
            run_id,
            decision,
            model,
            answer,
            pricing,
            index,
            assembly: &assembly,
            mechanism,
        })
        .map_err(AttemptError::other)
    }
}
