use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::Value;

use crate::app::App;
use crate::work::approval::ApprovalView;

use super::support::TimelineCache;

pub(crate) struct PublicKey {
    prompt: String,
    has_run: bool,
    run_id: Option<String>,
    state: String,
    pending: Option<String>,
    created_at: String,
    sending: bool,
    records_len: usize,
    records_ptr: usize,
    records_last_seq: Option<u64>,
    records_rev: u64,
    tool_calls_len: usize,
    tool_calls_ptr: usize,
    augment_fp: u64,
    outgoing_fp: u64,
}

pub(crate) struct PrivateKey {
    prompt: String,
    has_run: bool,
    run_id: Option<String>,
    state: String,
    pending: Option<String>,
    created_at: String,
    records_len: usize,
    records_ptr: usize,
    records_last_seq: Option<u64>,
    augment_fp: u64,
}

pub(super) fn record_seq(record: &Value) -> Option<u64> {
    record.get("run_seq").and_then(Value::as_u64)
}

fn public_state(app: &App) -> &str {
    app.current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or(if app.sending { "starting" } else { "completed" })
}

pub(super) fn public_effective_run_id(app: &App) -> Option<&str> {
    app.current_run
        .as_ref()
        .map(|run| run.id.as_str())
        .or_else(|| app.runs.first().map(|run| run.id.as_str()))
}

fn private_run_id(app: &App) -> Option<&str> {
    app.private.run.as_ref().map(|run| run.id.as_str())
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
        approval.decision.as_deref().unwrap_or(""),
        approval.decision_id.as_deref().unwrap_or(""),
    ] {
        hash_text(hasher, text);
    }
    for option in &approval.options {
        hash_text(hasher, &option.decision);
        hash_text(hasher, &option.label);
    }
}

fn approvals_fingerprint<'a>(approvals: impl Iterator<Item = &'a ApprovalView>) -> u64 {
    let mut hasher = DefaultHasher::new();
    for approval in approvals {
        hash_approval(&mut hasher, approval);
    }
    hasher.finish()
}

fn public_augment_fp(app: &App) -> u64 {
    let mut hasher = DefaultHasher::new();
    let run_id = public_effective_run_id(app);
    hash_text(&mut hasher, run_id.unwrap_or(""));
    app.work.batch_setting.hash(&mut hasher);
    app.details_rev.hash(&mut hasher);
    app.work.details.len().hash(&mut hasher);
    if let Some(run_id) = run_id {
        let pointer = app
            .work
            .details
            .get(run_id)
            .map(|detail| detail as *const _ as usize)
            .unwrap_or(0);
        pointer.hash(&mut hasher);
        approvals_fingerprint(
            app.work
                .approvals
                .iter()
                .filter(|approval| approval.run_id == run_id),
        )
        .hash(&mut hasher);
    } else {
        approvals_fingerprint(app.work.approvals.iter()).hash(&mut hasher);
    }
    hasher.finish()
}

fn private_augment_fp(app: &App) -> u64 {
    let mut hasher = DefaultHasher::new();
    let run_id = private_run_id(app);
    hash_text(&mut hasher, run_id.unwrap_or(""));
    approvals_fingerprint(
        app.work
            .approvals
            .iter()
            .filter(|approval| run_id.is_some_and(|id| approval.run_id == id)),
    )
    .hash(&mut hasher);
    hasher.finish()
}

pub(super) fn public_matches(cache: &TimelineCache<PublicKey>, app: &App) -> bool {
    cache.key.as_ref().is_some_and(|key| key.matches(app))
}

pub(super) fn private_matches(cache: &TimelineCache<PrivateKey>, app: &App) -> bool {
    cache.key.as_ref().is_some_and(|key| key.matches(app))
}

pub(super) fn public_capture(app: &App) -> PublicKey {
    PublicKey::capture(app)
}

pub(super) fn private_capture(app: &App) -> PrivateKey {
    PrivateKey::capture(app)
}

pub(super) fn public_append_eligible(cache: &TimelineCache<PublicKey>, app: &App) -> Option<usize> {
    let old = cache.key.as_ref()?;
    if !old.matches_without_records(app) || app.records.len() <= old.records_len {
        return None;
    }
    if old.records_len > 0 && record_seq(&app.records[old.records_len - 1]) != old.records_last_seq
    {
        return None;
    }
    Some(old.records_len)
}

pub(super) fn private_append_eligible(
    cache: &TimelineCache<PrivateKey>,
    app: &App,
) -> Option<usize> {
    let old = cache.key.as_ref()?;
    if !old.matches_without_records(app) || app.private.records.len() <= old.records_len {
        return None;
    }
    if old.records_len > 0
        && record_seq(&app.private.records[old.records_len - 1]) != old.records_last_seq
    {
        return None;
    }
    Some(old.records_len)
}

pub(super) fn set_public_key(cache: &mut TimelineCache<PublicKey>, app: &App) {
    cache.key = Some(PublicKey::capture(app));
}

pub(super) fn set_private_key(cache: &mut TimelineCache<PrivateKey>, app: &App) {
    cache.key = Some(PrivateKey::capture(app));
}

impl PublicKey {
    fn capture(app: &App) -> Self {
        Self {
            prompt: app.chat_prompt.clone(),
            has_run: app.current_run.is_some(),
            run_id: app.current_run.as_ref().map(|run| run.id.clone()),
            state: public_state(app).to_string(),
            pending: app
                .current_run
                .as_ref()
                .and_then(|run| run.pending_approval_id.clone()),
            created_at: app
                .current_run
                .as_ref()
                .map(|run| run.created_at.clone())
                .unwrap_or_default(),
            sending: app.sending,
            records_len: app.records.len(),
            records_ptr: app.records.as_ptr() as usize,
            records_last_seq: app.records.last().and_then(record_seq),
            records_rev: app.records_rev,
            tool_calls_len: app.tool_calls.len(),
            tool_calls_ptr: app.tool_calls.as_ptr() as usize,
            augment_fp: public_augment_fp(app),
            outgoing_fp: app.outgoing_fingerprint(),
        }
    }

    fn matches(&self, app: &App) -> bool {
        self.matches_without_records(app)
            && self.records_len == app.records.len()
            && self.records_ptr == app.records.as_ptr() as usize
            && self.records_last_seq == app.records.last().and_then(record_seq)
            && self.records_rev == app.records_rev
    }

    fn matches_without_records(&self, app: &App) -> bool {
        let pending = app
            .current_run
            .as_ref()
            .and_then(|run| run.pending_approval_id.as_deref());
        let created_at = app
            .current_run
            .as_ref()
            .map(|run| run.created_at.as_str())
            .unwrap_or("");
        self.prompt == app.chat_prompt
            && self.has_run == app.current_run.is_some()
            && self.run_id.as_deref() == app.current_run.as_ref().map(|run| run.id.as_str())
            && self.state == public_state(app)
            && self.pending.as_deref() == pending
            && self.created_at == created_at
            && self.sending == app.sending
            && self.records_rev == app.records_rev
            && self.tool_calls_len == app.tool_calls.len()
            && self.tool_calls_ptr == app.tool_calls.as_ptr() as usize
            && self.augment_fp == public_augment_fp(app)
            && self.outgoing_fp == app.outgoing_fingerprint()
    }
}

impl PrivateKey {
    fn capture(app: &App) -> Self {
        Self {
            prompt: app.private.prompt.clone(),
            has_run: app.private.run.is_some(),
            run_id: app.private.run.as_ref().map(|run| run.id.clone()),
            state: app.private.state().to_string(),
            pending: app
                .private
                .run
                .as_ref()
                .and_then(|run| run.pending_approval_id.clone()),
            created_at: app
                .private
                .run
                .as_ref()
                .map(|run| run.created_at.clone())
                .unwrap_or_default(),
            records_len: app.private.records.len(),
            records_ptr: app.private.records.as_ptr() as usize,
            records_last_seq: app.private.records.last().and_then(record_seq),
            augment_fp: private_augment_fp(app),
        }
    }

    fn matches(&self, app: &App) -> bool {
        self.matches_without_records(app)
            && self.records_len == app.private.records.len()
            && self.records_ptr == app.private.records.as_ptr() as usize
            && self.records_last_seq == app.private.records.last().and_then(record_seq)
    }

    fn matches_without_records(&self, app: &App) -> bool {
        let pending = app
            .private
            .run
            .as_ref()
            .and_then(|run| run.pending_approval_id.as_deref());
        let created_at = app
            .private
            .run
            .as_ref()
            .map(|run| run.created_at.as_str())
            .unwrap_or("");
        self.prompt == app.private.prompt
            && self.has_run == app.private.run.is_some()
            && self.run_id.as_deref() == private_run_id(app)
            && self.state == app.private.state()
            && self.pending.as_deref() == pending
            && self.created_at == created_at
            && self.augment_fp == private_augment_fp(app)
    }
}
