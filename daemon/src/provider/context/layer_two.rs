use std::collections::VecDeque;

use crate::json::Json;

use super::input::make_input;
use super::layer_one::{Layout, Processed};
use super::{
    CondenseBlock, CondenseInput, CondenseReply, FiredCondense, FrozenPrefix, HistoryOutcome,
    SummaryBlock, estimate_tokens, source_hash, summary_message, threshold_tokens,
};

const CHUNK_SPAN_TARGET_TOKENS: u64 = 3072;

struct Existing {
    source_indices: Vec<usize>,
    source_messages: Vec<Json>,
    matched: Vec<SummaryBlock>,
    covered: usize,
    before_messages: Vec<Json>,
    before_tokens: u64,
    before_bytes: usize,
    frozen: FrozenPrefix,
}

struct CondenseMeta {
    context_length: u32,
    fraction: f64,
    threshold: u64,
    original_tokens: u64,
    layer_one_tokens: u64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn condense<F>(
    processed: Processed,
    blocks: &[SummaryBlock],
    context_length: u32,
    fraction: f64,
    original_tokens: u64,
    layer_one_tokens: u64,
    allow_condense: bool,
    mut summarize: F,
) -> Result<HistoryOutcome, String>
where
    F: FnMut(&CondenseInput) -> CondenseReply,
{
    let existing = existing(&processed, blocks);
    let meta = CondenseMeta {
        context_length,
        fraction,
        threshold: threshold_tokens(context_length, fraction),
        original_tokens,
        layer_one_tokens,
    };
    let has_remaining = existing.covered < existing.source_messages.len();
    if !allow_condense || !has_remaining || existing.before_tokens < meta.threshold {
        return Ok(history_outcome(
            existing.before_messages,
            existing.matched,
            existing.frozen,
            None,
            None,
            meta,
        ));
    }
    let queue = split_chunks(&existing.source_messages[existing.covered..]);
    condense_remaining(&processed, existing, queue, meta, &mut summarize)
}

fn condense_remaining<F>(
    processed: &Processed,
    existing: Existing,
    mut queue: VecDeque<Vec<Json>>,
    meta: CondenseMeta,
    summarize: &mut F,
) -> Result<HistoryOutcome, String>
where
    F: FnMut(&CondenseInput) -> CondenseReply,
{
    let mut summaries = Vec::new();
    while let Some(chunk) = queue.pop_front() {
        let input = make_input(&processed.messages, &processed.layout, chunk.clone());
        match summarize(&input) {
            CondenseReply::Summary(text) => {
                let trimmed = text.trim().to_string();
                if trimmed.is_empty() {
                    return Ok(blocked_outcome(
                        existing,
                        CondenseBlock::provider("the condenser returned an empty summary"),
                        meta,
                    ));
                }
                summaries.push(trimmed);
            }
            CondenseReply::Shrink(_) if chunk.len() > 1 => split_front(&mut queue, chunk),
            CondenseReply::Shrink(block) | CondenseReply::Blocked(block) => {
                return Ok(blocked_outcome(existing, block, meta));
            }
        }
    }
    let summary = summaries.join("\n\n");
    if summary.is_empty() {
        return Ok(blocked_outcome(
            existing,
            CondenseBlock::provider("the condenser returned an empty summary"),
            meta,
        ));
    }
    Ok(finish(processed, existing, &summary, summaries.len(), meta))
}

fn split_chunks(source: &[Json]) -> VecDeque<Vec<Json>> {
    let mut chunks = VecDeque::new();
    let mut current: Vec<Json> = Vec::new();
    for message in source {
        if !current.is_empty() {
            let mut trial = current.clone();
            trial.push(message.clone());
            if estimate_tokens(&trial) > CHUNK_SPAN_TARGET_TOKENS {
                chunks.push_back(std::mem::take(&mut current));
            }
        }
        current.push(message.clone());
    }
    if !current.is_empty() {
        chunks.push_back(current);
    }
    chunks
}

fn split_front(queue: &mut VecDeque<Vec<Json>>, chunk: Vec<Json>) {
    let middle = chunk.len() / 2;
    let left = chunk[..middle].to_vec();
    let right = chunk[middle..].to_vec();
    queue.push_front(right);
    queue.push_front(left);
}

fn existing(processed: &Processed, blocks: &[SummaryBlock]) -> Existing {
    let source_indices = middle_source_indices(&processed.layout);
    let source_messages: Vec<Json> = source_indices
        .iter()
        .map(|index| processed.messages[*index].clone())
        .collect();
    let (matched, covered) = match_blocks(&source_messages, blocks);
    let summaries: Vec<String> = matched.iter().map(|block| block.summary.clone()).collect();
    let before_messages = compose(
        &processed.messages,
        &processed.layout,
        &source_indices,
        covered,
        &summaries,
        false,
    );
    let before_tokens = estimate_tokens(&before_messages);
    let before_bytes = Json::Array(before_messages.clone()).to_string().len();
    Existing {
        source_indices,
        source_messages,
        matched,
        covered,
        before_messages,
        before_tokens,
        before_bytes,
        frozen: processed.frozen.clone(),
    }
}

fn finish(
    processed: &Processed,
    existing: Existing,
    summary: &str,
    chunks: usize,
    meta: CondenseMeta,
) -> HistoryOutcome {
    let remaining = &existing.source_messages[existing.covered..];
    let block = SummaryBlock {
        source_count: remaining.len(),
        source_hash: source_hash(remaining),
        summary: summary.to_string(),
    };
    let blocks = appended_blocks(&existing.matched, block.clone());
    let summaries = appended_summaries(&existing.matched, summary);
    let messages = compose(
        &processed.messages,
        &processed.layout,
        &existing.source_indices,
        existing.covered,
        &summaries,
        true,
    );
    let after_tokens = estimate_tokens(&messages);
    let after_bytes = Json::Array(messages.clone()).to_string().len();
    let fired = FiredCondense {
        span: existing.matched.len(),
        source_count: block.source_count,
        source_hash: block.source_hash,
        before_tokens: existing.before_tokens,
        after_tokens,
        before_bytes: existing.before_bytes,
        after_bytes,
        chunks,
    };
    history_outcome(
        messages,
        blocks,
        processed.frozen.clone(),
        Some(fired),
        None,
        meta,
    )
}

fn blocked_outcome(existing: Existing, block: CondenseBlock, meta: CondenseMeta) -> HistoryOutcome {
    history_outcome(
        existing.before_messages,
        existing.matched,
        existing.frozen,
        None,
        Some(block),
        meta,
    )
}

fn appended_blocks(matched: &[SummaryBlock], block: SummaryBlock) -> Vec<SummaryBlock> {
    let mut blocks = matched.to_vec();
    blocks.push(block);
    blocks
}

fn appended_summaries(matched: &[SummaryBlock], summary: &str) -> Vec<String> {
    let mut summaries: Vec<String> = matched.iter().map(|item| item.summary.clone()).collect();
    summaries.push(summary.to_string());
    summaries
}

fn history_outcome(
    messages: Vec<Json>,
    blocks: Vec<SummaryBlock>,
    frozen: FrozenPrefix,
    fired: Option<FiredCondense>,
    blocked: Option<CondenseBlock>,
    meta: CondenseMeta,
) -> HistoryOutcome {
    HistoryOutcome {
        messages,
        blocks,
        fired,
        blocked,
        frozen,
        context_limit_shrink: false,
        context_length: meta.context_length,
        fraction: meta.fraction,
        threshold_tokens: meta.threshold,
        original_tokens: meta.original_tokens,
        layer_one_tokens: meta.layer_one_tokens,
    }
}

fn middle_source_indices(layout: &Layout) -> Vec<usize> {
    (layout.head_end..layout.tail_start)
        .filter(|index| !layout.approval[*index])
        .collect()
}

fn match_blocks(source: &[Json], blocks: &[SummaryBlock]) -> (Vec<SummaryBlock>, usize) {
    let mut matched = Vec::new();
    let mut offset = 0usize;
    for block in blocks {
        if block.source_count == 0 || offset + block.source_count > source.len() {
            break;
        }
        let slice = &source[offset..offset + block.source_count];
        if source_hash(slice) != block.source_hash {
            break;
        }
        matched.push(block.clone());
        offset += block.source_count;
    }
    (matched, offset)
}

fn compose(
    messages: &[Json],
    layout: &Layout,
    source_indices: &[usize],
    covered: usize,
    summaries: &[String],
    replace_all_remaining: bool,
) -> Vec<Json> {
    let mut out = Vec::new();
    out.extend_from_slice(&messages[..layout.head_end]);
    for summary in summaries {
        out.push(summary_message(summary));
    }
    let mut rank = 0usize;
    for (index, message) in messages
        .iter()
        .enumerate()
        .take(layout.tail_start)
        .skip(layout.head_end)
    {
        if layout.approval[index] {
            out.push(message.clone());
            continue;
        }
        let is_source = source_indices.get(rank) == Some(&index);
        if !is_source {
            out.push(message.clone());
            continue;
        }
        if rank >= covered && !replace_all_remaining {
            out.push(message.clone());
        }
        rank += 1;
    }
    out.extend_from_slice(&messages[layout.tail_start..]);
    out
}
