//! Prefix stability accounting. Provider prompt caches only pay off when each
//! request extends the previous request unchanged. Two mid-run mutations cannot
//! be avoided by the router: layer-two condensation at the context threshold
//! (an explicit summary replaces the oldest middle span) and a client changing
//! the tool list or earlier history between steps. Both are recorded here as a
//! `prefix.mutation` unmapped record naming the first changed point and the
//! estimated re-read tokens; the reasoning is the suffix from that point must
//! miss cache and be re-read (or written) by the provider.

use crate::json::Json;

use crate::provider::prompt;
use crate::provider::routing::RouteDecision;

use super::context::ContextBody;
use super::{Router, RouterError};

impl Router {
    pub(super) fn record_prefix_mutation(
        &self,
        run_id: &str,
        body: &Json,
        decision: &RouteDecision,
        context: &ContextBody,
        private: bool,
    ) -> Result<(), RouterError> {
        let route = format!("{}/{}", decision.provider.provider.id, decision.model.id);
        let tools = body.get("tools");
        let messages = body.get("messages").and_then(Json::as_array).unwrap_or(&[]);
        let delta = self.context.check_prefix(
            run_id,
            &route,
            tools,
            messages,
            context.condensed,
            context.context_limit_shrink,
        );
        if private {
            return Ok(());
        }
        let Some(delta) = delta else {
            return Ok(());
        };
        let raw = mutation_payload(&route, decision, &delta);
        self.store
            .append_unmapped(run_id, "hutch:router", "prefix stability", raw)
            .map(|_| ())
            .map_err(|error| RouterError::new(format!("transcript store: {error}")))
    }
}

fn mutation_payload(
    route: &str,
    decision: &RouteDecision,
    delta: &crate::provider::context::PrefixDelta,
) -> Json {
    let mechanism = prompt::cache_mechanism(decision.provider.provider.kind, &decision.model);
    let prompt_price = decision.model.pricing.prompt_per_token;
    let estimated_cost = delta.re_read_tokens as f64 * prompt_price;
    Json::object(vec![
        ("event", Json::string("prefix.mutation")),
        (
            "reasons",
            Json::Array(
                delta
                    .reasons
                    .iter()
                    .map(|reason| Json::string(*reason))
                    .collect(),
            ),
        ),
        ("route", Json::string(route)),
        (
            "first_changed_message",
            Json::from(delta.first_changed_message),
        ),
        ("re_read_bytes", Json::from(delta.re_read_bytes)),
        ("re_read_tokens_estimate", Json::from(delta.re_read_tokens)),
        ("estimated_re_read_cost_usd", Json::from(estimated_cost)),
        ("prompt_per_token", Json::from(prompt_price)),
        ("cache_mechanism", Json::string(mechanism.as_str())),
        (
            "cost_basis",
            Json::string(
                "estimated_re_read_tokens * prompt_per_token; provider cache read/write tokens stay in cache.measurement",
            ),
        ),
        (
            "note",
            Json::string(
                "prefix changed mid-run: every token from the first change onward misses cache; see the prefix stability state-back",
            ),
        ),
    ])
}
