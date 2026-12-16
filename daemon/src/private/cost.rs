use crate::store::{
    CostInput, Direction, EventType, RecordDraft, Source, SourceKind, Store, Total, run_total,
};
use crate::time::now_rfc3339;

/// The only record a private run writes: its cost, with the bot and the time
/// carried by the record envelope. No prompt, response, tool or routing text.
pub fn record_private_cost(
    store: &Store,
    run_id: &str,
    bot_id: &str,
    provider_id: &str,
    tick_seq: u64,
    cost: &CostInput,
) -> Result<Total, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    let prior = run_total(&records, run_id);
    let (cost_json, tick_total) = cost.record();
    let total = prior.merged(tick_total);
    let payload = crate::store::payload::budget_tick_with_bot(
        cost_json,
        total.spent_usd(),
        total.spent_usd(),
        bot_id,
    );
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            now_rfc3339(),
            Source {
                kind: SourceKind::Provider,
                reference: provider_id.to_string(),
                seq: Some(tick_seq),
                direction: Some(Direction::In),
            },
            payload,
        ))
        .map_err(|error| error.to_string())?;
    Ok(total)
}
