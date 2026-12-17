//! Condenser call construction, hard request cap, reserve budget check and the
//! one-shot send path for the separate housekeeping route.

use crate::policy::config::PolicyFiles;
use crate::provider::context::{
    self, CONDENSE_MAX_OUTPUT_TOKENS, CondenseBlock, CondenseInput, CondenseReply,
    MAX_CONDENSE_REQUEST_TOKENS,
};
use crate::provider::housekeeping;
use crate::provider::http::HttpRequest;
use crate::provider::policy_caps::remaining_run_budget;
use crate::provider::pricing::ResolvedPricing;
use crate::provider::prompt;
use crate::provider::request::{self, AttemptError, ProviderAnswer};
use crate::provider::routing::{RouteDecision, RunRequest, output_ceiling};
use crate::provider::types::Difficulty;
use crate::time::now_rfc3339;

use super::super::record::build_cost_with_id;
use super::{Router, RouterError};

pub(super) struct HousekeepingTarget {
    pub(super) policy: PolicyFiles,
    pub(super) route: Result<RouteDecision, String>,
    secret: Result<Option<String>, String>,
}

impl Router {
    pub(super) fn housekeeping_target(
        &self,
        bot_id: &str,
        main_decision: &RouteDecision,
        main_secret: Option<&str>,
        private: bool,
    ) -> HousekeepingTarget {
        let policy = PolicyFiles::load(&self.app_data);
        if private {
            return HousekeepingTarget {
                policy,
                route: Ok(main_decision.clone()),
                secret: Ok(main_secret.map(str::to_string)),
            };
        }
        let route = self
            .load()
            .map_err(|error| error.message)
            .and_then(|config| {
                housekeeping::resolve_housekeeping_route(
                    &config,
                    &policy,
                    &self.store,
                    housekeeping::CONDENSER_STEP,
                )
            });
        let secret = match &route {
            Ok(route) => self
                .secret_for(&route.provider, bot_id)
                .map_err(|error| error.message),
            Err(_) => Ok(None),
        };
        HousekeepingTarget {
            policy,
            route,
            secret,
        }
    }

    pub(super) fn condense_chunk(
        &self,
        run_id: &str,
        bot_id: &str,
        target: &HousekeepingTarget,
        private: bool,
        input: &CondenseInput,
    ) -> CondenseReply {
        let route = match &target.route {
            Ok(route) => route,
            Err(message) => return CondenseReply::Blocked(CondenseBlock::route(message.clone())),
        };
        let secret = match &target.secret {
            Ok(secret) => secret.as_deref(),
            Err(message) => return CondenseReply::Blocked(CondenseBlock::route(message.clone())),
        };
        let http_request = match self.condense_http(bot_id, route, secret, private, input) {
            Ok(request) => request,
            Err(_) => {
                return CondenseReply::Blocked(CondenseBlock::provider(
                    "the housekeeping condense request could not be built",
                ));
            }
        };
        let input_tokens = estimate_request_tokens(&http_request);
        if input_tokens > MAX_CONDENSE_REQUEST_TOKENS {
            return CondenseReply::Shrink(CondenseBlock::cap(format!(
                "the condense request estimate {input_tokens} tokens exceeds the hard cap of {MAX_CONDENSE_REQUEST_TOKENS} estimated tokens"
            )));
        }
        if let Some(block) = self.budget_refusal(run_id, route, input_tokens, &target.policy) {
            return CondenseReply::Shrink(block);
        }
        self.send_condense(run_id, bot_id, route, secret, private, &http_request)
    }

    fn condense_http(
        &self,
        bot_id: &str,
        route: &RouteDecision,
        secret: Option<&str>,
        private: bool,
        input: &CondenseInput,
    ) -> Result<HttpRequest, String> {
        let mut request = RunRequest::new(context::build_condense_prompt(input));
        request.bot_id = bot_id.to_string();
        request.system = context::CONDENSER_SYSTEM.to_string();
        request.private = private;
        request.difficulty = Difficulty::Standard;
        request.max_tokens = CONDENSE_MAX_OUTPUT_TOKENS;
        request.user_visible = false;
        let assembly = prompt::assemble(&request);
        request::build_request(
            &route.provider.provider,
            &route.model,
            &request,
            route.variant.as_deref(),
            &route.routing,
            secret,
            &assembly,
        )
    }

    fn budget_refusal(
        &self,
        run_id: &str,
        route: &RouteDecision,
        input_tokens: u64,
        policy: &PolicyFiles,
    ) -> Option<CondenseBlock> {
        let output_tokens = u64::from(output_ceiling(
            CONDENSE_MAX_OUTPUT_TOKENS,
            route.model.max_output_tokens,
        ));
        let estimated_cost = (input_tokens as f64) * route.model.pricing.prompt_per_token
            + (output_tokens as f64) * route.model.pricing.completion_per_token;
        let now = now_rfc3339();
        let day = now.get(0..10).unwrap_or(&now);
        match remaining_run_budget(&policy.config.caps, &self.store, run_id, day) {
            Err(reason) => Some(CondenseBlock::budget(format!(
                "the remaining run budget cannot be established: {reason}"
            ))),
            Ok(Some(remaining)) if estimated_cost > remaining => {
                Some(CondenseBlock::budget(format!(
                    "the condense request estimate ${estimated_cost:.6} exceeds the remaining run budget of ${remaining:.6} under the applicable caps"
                )))
            }
            _ => None,
        }
    }

    fn send_condense(
        &self,
        run_id: &str,
        bot_id: &str,
        route: &RouteDecision,
        secret: Option<&str>,
        private: bool,
        http_request: &HttpRequest,
    ) -> CondenseReply {
        let answer = match request::send_attempt(
            self.transport.as_ref(),
            http_request,
            &route.provider.provider,
        ) {
            Ok(answer) => answer,
            Err(error) => return CondenseReply::Blocked(provider_block(&error, route)),
        };
        let summary = answer.content.trim().to_string();
        if summary.is_empty() {
            return CondenseReply::Blocked(CondenseBlock::provider(
                "the condenser returned an empty summary",
            ));
        }
        let usage_present = answer.input_tokens > 0 || answer.output_tokens > 0;
        let pricing = self.proxy_pricing(route, &route.model, &answer, usage_present, secret);
        if self
            .record_condenser_cost(run_id, bot_id, route, &answer, pricing, private)
            .is_err()
        {
            return CondenseReply::Blocked(CondenseBlock::provider(
                "the condenser cost could not be recorded",
            ));
        }
        CondenseReply::Summary(summary)
    }

    fn record_condenser_cost(
        &self,
        run_id: &str,
        bot_id: &str,
        decision: &RouteDecision,
        answer: &ProviderAnswer,
        pricing: ResolvedPricing,
        private: bool,
    ) -> Result<(), RouterError> {
        let tick_seq = self.condense_tick_seq(run_id)?;
        let (cost, _, tick_total) = build_cost_with_id(
            format!("cost-{run_id}-condense-{tick_seq}"),
            decision,
            &decision.model,
            answer,
            pricing.unit_prices,
        );
        if private {
            return crate::private::record_private_cost(
                &self.store,
                run_id,
                bot_id,
                &decision.provider.provider.id,
                tick_seq,
                &cost,
            )
            .map(|_| ())
            .map_err(RouterError::new);
        }
        let prior = self
            .store
            .run(run_id)
            .map_err(super::context::store_error)?
            .map(|detail| detail.run.cost)
            .unwrap_or_default();
        self.append_proxy_tick(run_id, decision, tick_seq, &cost, prior.merged(tick_total))
    }

    fn condense_tick_seq(&self, run_id: &str) -> Result<u64, RouterError> {
        let records = self.store.records().map_err(super::context::store_error)?;
        let count = records
            .iter()
            .filter(|record| {
                record.get("run_id").and_then(crate::json::Json::as_str) == Some(run_id)
                    && record.get("type").and_then(crate::json::Json::as_str) == Some("budget.tick")
            })
            .count() as u64;
        Ok(count + 1)
    }
}

fn estimate_request_tokens(request: &HttpRequest) -> u64 {
    let bytes = request.body.as_ref().map_or(0, String::len) as u64;
    (bytes.saturating_add(3)) / 4
}

fn provider_block(error: &AttemptError, route: &RouteDecision) -> CondenseBlock {
    let route_text = format!(
        "provider {} and model {}",
        route.provider.provider.id, route.model.id
    );
    if error.billing {
        CondenseBlock::billing(format!(
            "the housekeeping condenser route ({route_text}) refused the condense request on billing grounds"
        ))
    } else {
        CondenseBlock::provider(format!(
            "the housekeeping condenser route ({route_text}) could not complete the condense request"
        ))
    }
}
