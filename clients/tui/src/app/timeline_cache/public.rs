use crate::app::App;
use crate::transcript::{Item, TimelineBuilder, is_terminal_state};

use super::keys::{self, PublicKey};
use super::support::{TimelineCache, approval_ids_in, last_tool_index};

#[derive(Default)]
pub(crate) struct PublicTimelineCache(pub(super) TimelineCache<PublicKey>);

impl PublicTimelineCache {
    pub(super) fn ensure(&mut self, app: &App) {
        if keys::public_matches(&self.0, app) {
            return;
        }
        if self.try_append(app) {
            return;
        }
        self.rebuild(app);
    }

    fn try_append(&mut self, app: &App) -> bool {
        if !self.0.incremental {
            return false;
        }
        let Some(old_len) = keys::public_append_eligible(&self.0, app) else {
            return false;
        };
        if app.current_run.is_none() && app.chat_prompt.is_empty() {
            keys::set_public_key(&mut self.0, app);
            return true;
        }
        let Some(builder) = self.0.builder.as_mut() else {
            return false;
        };
        builder.items.truncate(self.0.base_len);
        for record in &app.records[old_len..] {
            builder.apply_record(record);
        }
        self.0.finish_with_overlay();
        self.add_outgoing(app);
        keys::set_public_key(&mut self.0, app);
        true
    }

    /// Queued and refused messages go last, after everything the run wrote.
    fn add_outgoing(&mut self, app: &App) {
        let outgoing = app.outgoing_items();
        if let Some(builder) = self.0.builder.as_mut() {
            builder.items.extend(outgoing);
        }
    }

    fn rebuild(&mut self, app: &App) {
        self.0.clear_state();
        let key = keys::public_capture(app);
        if app.current_run.is_none() && app.chat_prompt.is_empty() {
            let outgoing = app.outgoing_items();
            if !outgoing.is_empty() {
                self.0.separate = Some(outgoing);
            }
            self.0.key = Some(key);
            return;
        }
        let builder = build_builder(app);
        if self.augment_needed(app, builder.items()) {
            let cost = builder.cost();
            let pending = builder.pending_questions().to_vec();
            let mut items = builder.into_items();
            self.0.cost = cost;
            self.0.pending_questions = pending;
            app.augment_timeline(&mut items);
            self.0.last_tool = last_tool_index(&items);
            items.extend(app.outgoing_items());
            self.0.separate = Some(items);
            self.0.incremental = false;
        } else {
            self.0.builder = Some(builder);
            self.0.finish_with_overlay();
            self.add_outgoing(app);
            self.0.incremental = true;
        }
        self.0.key = Some(key);
    }

    fn augment_needed(&self, app: &App, items: &[Item]) -> bool {
        let run_id = keys::public_effective_run_id(app);
        let batched = run_id.map(|id| app.batched_ids(id)).unwrap_or_default();
        if !batched.is_empty() {
            return true;
        }
        let existing = approval_ids_in(items);
        run_id.is_some_and(|id| {
            app.work
                .approvals
                .iter()
                .filter(|approval| approval.run_id == id)
                .any(|approval| !existing.contains(approval.id.as_str()))
        })
    }

    pub(super) fn is_current(&self, app: &App) -> bool {
        keys::public_matches(&self.0, app)
    }

    pub(super) fn items(&self) -> &[Item] {
        self.0.items()
    }

    pub(super) fn last_tool(&self) -> Option<usize> {
        self.0.last_tool
    }

    pub(super) fn cost_value(&self) -> Option<f64> {
        self.0.cost.value()
    }

    pub(super) fn pending_questions(&self) -> &[crate::work::question::QuestionCard] {
        &self.0.pending_questions
    }
}

fn build_builder(app: &App) -> TimelineBuilder {
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or(if app.sending { "starting" } else { "completed" });
    let pending = app
        .current_run
        .as_ref()
        .and_then(|run| run.pending_approval_id.as_deref());
    let created_at = app
        .current_run
        .as_ref()
        .map(|run| run.created_at.as_str())
        .unwrap_or("");
    let terminal = is_terminal_state(state);
    let waiting = state == "waiting_approval" || (pending.is_some() && !terminal);
    let mut builder = TimelineBuilder::new(
        &app.chat_prompt,
        created_at,
        terminal,
        waiting,
        &app.tool_calls,
    );
    for record in &app.records {
        builder.apply_record(record);
    }
    builder
}
