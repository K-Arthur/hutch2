use crate::json::Json;

use super::layer_one;
use super::{
    CondenseInput, CondenseReply, FrozenEntry, HistoryOutcome, SummaryBlock, estimate_tokens,
};

/// Model-aware history processing: DeepSeek routes use the earlier family
/// compaction threshold while other routes keep the fraction.
#[allow(clippy::too_many_arguments)]
pub fn process_history_for_model<F>(
    messages: &[Json],
    previous_blocks: &[SummaryBlock],
    frozen: &[FrozenEntry],
    model_id: &str,
    context_length: u32,
    fraction: f64,
    allow_condense: bool,
    summarize: F,
) -> Result<HistoryOutcome, String>
where
    F: FnMut(&CondenseInput) -> CondenseReply,
{
    let original_tokens = estimate_tokens(messages);
    let (layer, context_limit_shrink) = layer_one_for_run(messages, frozen, context_length);
    let layer_one_tokens = estimate_tokens(&layer.messages);
    let threshold =
        crate::provider::deepseek::compaction_threshold(model_id, context_length, fraction);
    let mut outcome = super::layer_two::condense(
        layer,
        previous_blocks,
        context_length,
        fraction,
        threshold,
        original_tokens,
        layer_one_tokens,
        allow_condense,
        summarize,
    )?;
    outcome.context_limit_shrink = context_limit_shrink;
    Ok(outcome)
}

/// Layer one normally freezes messages once sent so the provider prefix stays
/// stable. If the frozen history would already reach the model's hard context
/// length, prefix stability is sacrificed to keep the run alive; the caller
/// records this as `context_limit_shrink` with its re-read cost.
fn layer_one_for_run(
    messages: &[Json],
    frozen: &[FrozenEntry],
    context_length: u32,
) -> (layer_one::Processed, bool) {
    let layer = layer_one::process(messages, frozen);
    if frozen.is_empty() || estimate_tokens(&layer.messages) < u64::from(context_length) {
        return (layer, false);
    }
    let fresh = layer_one::process(messages, &[]);
    if estimate_tokens(&fresh.messages) < estimate_tokens(&layer.messages) {
        (fresh, true)
    } else {
        (layer, false)
    }
}
