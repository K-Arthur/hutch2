use crate::json::Json;
use crate::store::{EventType, NonTokenCostInput, RecordDraft, Source, payload};

use super::{ToolCost, ToolHost};

impl ToolHost {
    pub(super) fn record_root_cost(
        &self,
        run_id: &str,
        tool_call_id: &str,
        source_ref: &str,
        index: usize,
        cost: &ToolCost,
        now: &str,
    ) -> Result<(), String> {
        let cost_id = format!("cost-{run_id}-{tool_call_id}-{index}");
        let (cost_json, tick_total) = NonTokenCostInput {
            cost_id: &cost_id,
            model: &cost.model,
            provider: &cost.provider,
            serving_endpoint: cost.serving_endpoint.as_deref(),
            known_usd: cost.known_usd,
            provider_cost_usd: cost.provider_cost_usd,
        }
        .record();
        let prior = self
            .store
            .run(run_id)
            .map_err(|error| error.to_string())?
            .map(|detail| detail.run.cost)
            .unwrap_or_default();
        let merged = prior.merged(tick_total);
        let payload = Json::object(vec![
            ("cost", cost_json),
            ("run_total_usd", Json::from(merged.spent_usd())),
            ("session_total_usd", Json::from(merged.spent_usd())),
        ]);
        self.store
            .append(RecordDraft::new(
                EventType::BudgetTick,
                run_id,
                now,
                Source::hutch(source_ref),
                payload,
            ))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

pub fn denial_receipt(
    tool_call_id: &str,
    approval_id: Option<&str>,
    command: Option<&str>,
    target: Option<&str>,
    output: Option<&str>,
    now: &str,
) -> payload::Receipt {
    payload::Receipt {
        receipt_id: format!("receipt-{tool_call_id}"),
        kind: "denial".to_string(),
        tool_call_id: tool_call_id.to_string(),
        approval_id: approval_id.map(str::to_string),
        outcome: "denied".to_string(),
        command: command.map(str::to_string),
        target: target.map(str::to_string),
        output: output.map(str::to_string),
        output_truncated: false,
        recorded_at: now.to_string(),
        source_form: "standalone".to_string(),
    }
}
