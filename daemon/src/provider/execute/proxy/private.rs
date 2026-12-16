use crate::provider::pricing::ResolvedPricing;
use crate::provider::routing::RouteDecision;
use crate::provider::types::ModelMetadata;

use crate::provider::{Router, RouterError};

use super::super::record::build_cost_with_id;
use super::{ProxyResponse, UpstreamSuccess};

impl Router {
    /// A private run records cost only: no routing decision, no cache
    /// measurement, no fallback record, no content.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_private_success(
        &self,
        run_id: &str,
        bot_id: &str,
        decision: &RouteDecision,
        model: &ModelMetadata,
        upstream: UpstreamSuccess,
        pricing: ResolvedPricing,
        stream: bool,
    ) -> Result<ProxyResponse, RouterError> {
        let tick_seq = self
            .store
            .records()
            .map_err(|error| RouterError::new(error.to_string()))?
            .iter()
            .filter(|record| {
                record.get("run_id").and_then(|value| value.as_str()) == Some(run_id)
                    && record.get("type").and_then(|value| value.as_str()) == Some("budget.tick")
            })
            .count() as u64
            + 1;
        let (cost, _, _) = build_cost_with_id(
            format!("cost-{run_id}-private-{tick_seq}"),
            decision,
            model,
            &upstream.answer,
            pricing.unit_prices,
        );
        crate::private::record_private_cost(
            &self.store,
            run_id,
            bot_id,
            &decision.provider.provider.id,
            tick_seq,
            &cost,
        )
        .map_err(RouterError::new)?;
        Ok(ProxyResponse {
            content_type: if stream {
                "text/event-stream; charset=utf-8"
            } else {
                "application/json; charset=utf-8"
            },
            body: upstream.body,
        })
    }
}
