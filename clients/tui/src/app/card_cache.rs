use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::app::App;
use crate::work::approval::ApprovalView;
use crate::work::inbox::ApprovalCard;

#[derive(Default)]
pub(crate) struct CardCache {
    entries: HashMap<String, CachedCard>,
}

struct CachedCard {
    signature: u64,
    card: ApprovalCard,
}

impl CardCache {
    pub(crate) fn get(&self, approval_id: &str, signature: u64) -> Option<ApprovalCard> {
        self.entries
            .get(approval_id)
            .filter(|entry| entry.signature == signature)
            .map(|entry| entry.card.clone())
    }

    pub(crate) fn insert(&mut self, approval_id: String, signature: u64, card: ApprovalCard) {
        self.entries
            .insert(approval_id, CachedCard { signature, card });
    }
}

fn hash_text(hasher: &mut DefaultHasher, text: &str) {
    text.hash(hasher);
    0xffu8.hash(hasher);
}

fn hash_approval(hasher: &mut DefaultHasher, approval: &ApprovalView) {
    for text in [
        approval.id.as_str(),
        approval.run_id.as_str(),
        approval.state.as_str(),
        approval.action.class.as_str(),
        approval.action.tool.as_str(),
        approval.target.kind.as_str(),
        approval.target.value.as_str(),
        approval.summary.as_str(),
        approval.requested_at.as_str(),
        approval.expires_at.as_str(),
        approval.decided_at.as_deref().unwrap_or(""),
        approval.decision.as_deref().unwrap_or(""),
        approval.standing_rule_id.as_deref().unwrap_or(""),
        approval.policy_reason.as_deref().unwrap_or(""),
        approval.decision_id.as_deref().unwrap_or(""),
        approval.source.backend.as_str(),
        approval.source.source_approval_id.as_str(),
        approval.source.correlation.as_str(),
    ] {
        hash_text(hasher, text);
    }
    approval.summary_truncated.hash(hasher);
    approval.cost_so_far.known.hash(hasher);
    approval
        .cost_so_far
        .amount_usd
        .map(f64::to_bits)
        .hash(hasher);
    approval.cost_so_far.basis.hash(hasher);
    approval.source.correlated_tool_call_id.hash(hasher);
    for option in &approval.options {
        hash_text(hasher, &option.decision);
        hash_text(hasher, &option.label);
    }
}

fn signature(app: &App, approval: &ApprovalView, refusal: Option<&str>) -> u64 {
    let mut hasher = DefaultHasher::new();
    hash_approval(&mut hasher, approval);
    hash_text(&mut hasher, refusal.unwrap_or(""));
    app.work.batch_setting.hash(&mut hasher);
    app.details_rev.hash(&mut hasher);
    app.work.details.len().hash(&mut hasher);
    if let Some(detail) = app.work.details.get(&approval.run_id) {
        (detail as *const _ as usize).hash(&mut hasher);
        detail.events.len().hash(&mut hasher);
        detail.tool_calls.len().hash(&mut hasher);
    }
    hasher.finish()
}

pub(crate) fn cached_card(
    app: &App,
    approval: &ApprovalView,
    refusal: Option<String>,
) -> ApprovalCard {
    let sig = signature(app, approval, refusal.as_deref());
    if let Some(card) = app.card_cache.borrow().get(&approval.id, sig) {
        return card;
    }
    let detail = app.work.details.get(&approval.run_id);
    let card = crate::work::inbox::build_card(approval, detail, app.work.batch_setting, refusal);
    app.card_cache
        .borrow_mut()
        .insert(approval.id.clone(), sig, card.clone());
    card
}
