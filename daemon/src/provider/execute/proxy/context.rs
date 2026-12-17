use crate::json::Json;
use crate::provider::context::{self, CondenseInput, FiredCondense, HistoryOutcome};
use crate::provider::http::HttpRequest;
use crate::provider::pricing::ResolvedPricing;
use crate::provider::prompt;
use crate::provider::request::{self, ProviderAnswer};
use crate::provider::routing::{RouteDecision, RunRequest};
use crate::provider::types::Difficulty;

use super::super::record::build_cost_with_id;
use super::super::redact_error;
use super::{Router, RouterError};

impl Router {
    pub(super) fn prepare_context(
        &self,
        run_id: &str,
        bot_id: &str,
        body: &Json,
        decision: &RouteDecision,
        secret: Option<&str>,
        private: bool,
    ) -> Result<Json, RouterError> {
        let messages = message_array(body)?;
        let fraction = context::threshold_fraction(&self.app_data).map_err(RouterError::new)?;
        let previous = self.context.blocks(run_id);
        let outcome = context::process_history(
            messages,
            &previous,
            decision.model.context_length,
            fraction,
            |input| {
                self.condense_span(run_id, bot_id, decision, secret, private, input)
                    .map_err(|error| error.message)
            },
        )
        .map_err(RouterError::new)?;
        self.context.replace_blocks(run_id, outcome.blocks.clone());
        self.maybe_record_condense(run_id, &outcome, decision, private)?;
        Ok(replace_messages(body, outcome.messages))
    }

    fn maybe_record_condense(
        &self,
        run_id: &str,
        outcome: &HistoryOutcome,
        decision: &RouteDecision,
        private: bool,
    ) -> Result<(), RouterError> {
        let Some(fired) = &outcome.fired else {
            return Ok(());
        };
        if private {
            return Ok(());
        }
        let raw = condense_event(outcome, fired, decision);
        self.store
            .append_unmapped(
                run_id,
                "hutch:context",
                "context condense: threshold crossed",
                raw,
            )
            .map(|_| ())
            .map_err(store_error)
    }

    fn condense_span(
        &self,
        run_id: &str,
        bot_id: &str,
        decision: &RouteDecision,
        secret: Option<&str>,
        private: bool,
        input: &CondenseInput,
    ) -> Result<String, RouterError> {
        let mut request = RunRequest::new(context::build_condense_prompt(input));
        request.bot_id = bot_id.to_string();
        request.system = context::CONDENSER_SYSTEM.to_string();
        request.private = private;
        request.difficulty = Difficulty::Standard;
        request.max_tokens = 512;
        request.user_visible = false;
        let assembly = prompt::assemble(&request);
        let http_request = self.condenser_request(&request, decision, secret, &assembly)?;
        let answer = request::send_attempt(
            self.transport.as_ref(),
            &http_request,
            &decision.provider.provider,
        )
        .map_err(|error| RouterError::new(redact_error(error, secret).message))?;
        let summary = answer.content.trim().to_string();
        if summary.is_empty() {
            return Err(RouterError::new("condenser returned an empty summary"));
        }
        let usage_present = answer.input_tokens > 0 || answer.output_tokens > 0;
        let pricing = self.proxy_pricing(decision, &decision.model, &answer, usage_present, secret);
        self.record_condenser_cost(run_id, bot_id, decision, &answer, pricing, private)?;
        Ok(summary)
    }

    fn condenser_request(
        &self,
        request: &RunRequest,
        decision: &RouteDecision,
        secret: Option<&str>,
        assembly: &prompt::PromptAssembly,
    ) -> Result<HttpRequest, RouterError> {
        request::build_request(
            &decision.provider.provider,
            &decision.model,
            request,
            decision.variant.as_deref(),
            &decision.routing,
            secret,
            assembly,
        )
        .map_err(RouterError::new)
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
            .map_err(store_error)?
            .map(|detail| detail.run.cost)
            .unwrap_or_default();
        self.append_proxy_tick(run_id, decision, tick_seq, &cost, prior.merged(tick_total))
    }

    fn condense_tick_seq(&self, run_id: &str) -> Result<u64, RouterError> {
        let records = self.store.records().map_err(store_error)?;
        let count = records
            .iter()
            .filter(|record| {
                record.get("run_id").and_then(Json::as_str) == Some(run_id)
                    && record.get("type").and_then(Json::as_str) == Some("budget.tick")
            })
            .count() as u64;
        Ok(count + 1)
    }
}

fn message_array(body: &Json) -> Result<&[Json], RouterError> {
    body.get("messages")
        .and_then(Json::as_array)
        .ok_or_else(|| RouterError::new("proxied request body has no messages array"))
}

fn condense_event(
    outcome: &HistoryOutcome,
    fired: &FiredCondense,
    decision: &RouteDecision,
) -> Json {
    Json::object(vec![
        ("event", Json::string("context.condense")),
        (
            "threshold",
            Json::object(vec![
                ("basis", Json::string("fraction_of_context_length")),
                ("fraction", Json::from(outcome.fraction)),
                ("context_length", Json::from(outcome.context_length)),
                ("threshold_tokens", Json::from(outcome.threshold_tokens)),
            ]),
        ),
        ("before_tokens", Json::from(fired.before_tokens)),
        ("after_tokens", Json::from(fired.after_tokens)),
        ("before_bytes", Json::from(fired.before_bytes)),
        ("after_bytes", Json::from(fired.after_bytes)),
        ("original_tokens", Json::from(outcome.original_tokens)),
        ("layer_one_tokens", Json::from(outcome.layer_one_tokens)),
        (
            "span",
            Json::object(vec![
                ("index", Json::from(fired.span)),
                ("messages", Json::from(fired.source_count)),
                ("source_sha256", Json::string(&fired.source_hash)),
            ]),
        ),
        (
            "model_used",
            Json::object(vec![
                ("provider", Json::string(&decision.provider.provider.id)),
                ("model", Json::string(&decision.model.id)),
            ]),
        ),
    ])
}

fn replace_messages(body: &Json, messages: Vec<Json>) -> Json {
    let Json::Object(mut entries) = body.clone() else {
        return body.clone();
    };
    if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "messages") {
        entry.1 = Json::Array(messages);
    } else {
        entries.push(("messages".to_string(), Json::Array(messages)));
    }
    Json::Object(entries)
}

fn store_error(error: crate::store::StoreError) -> RouterError {
    RouterError::new(format!("transcript store: {error}"))
}
