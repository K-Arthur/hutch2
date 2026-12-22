use crate::app::App;
use crate::transcript::{Item, TimelineBuilder, is_terminal_state};

use super::keys::{self, PrivateKey};
use super::support::{TimelineCache, approval_ids_in, last_tool_index};

#[derive(Default)]
pub(crate) struct PrivateTimelineCache(pub(super) TimelineCache<PrivateKey>);

impl PrivateTimelineCache {
    pub(super) fn ensure(&mut self, app: &App) {
        if keys::private_matches(&self.0, app) {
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
        let Some(old_len) = keys::private_append_eligible(&self.0, app) else {
            return false;
        };
        if app.private.run.is_none() && app.private.prompt.is_empty() {
            keys::set_private_key(&mut self.0, app);
            return true;
        }
        let Some(builder) = self.0.builder.as_mut() else {
            return false;
        };
        builder.items.truncate(self.0.base_len);
        for record in &app.private.records[old_len..] {
            builder.apply_record(record);
        }
        self.0.finish_with_overlay();
        keys::set_private_key(&mut self.0, app);
        true
    }

    fn rebuild(&mut self, app: &App) {
        self.0.clear_state();
        let key = keys::private_capture(app);
        if app.private.run.is_none() && app.private.prompt.is_empty() {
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
            app.augment_private_timeline(&mut items);
            self.0.last_tool = last_tool_index(&items);
            self.0.separate = Some(items);
            self.0.incremental = false;
        } else {
            self.0.builder = Some(builder);
            self.0.finish_with_overlay();
            self.0.incremental = true;
        }
        self.0.key = Some(key);
    }

    fn augment_needed(&self, app: &App, items: &[Item]) -> bool {
        let Some(run_id) = app.private.run.as_ref().map(|run| run.id.as_str()) else {
            return false;
        };
        let existing = approval_ids_in(items);
        app.work
            .approvals
            .iter()
            .filter(|approval| approval.run_id == run_id)
            .any(|approval| !existing.contains(approval.id.as_str()))
    }

    pub(super) fn is_current(&self, app: &App) -> bool {
        keys::private_matches(&self.0, app)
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
}

fn build_builder(app: &App) -> TimelineBuilder {
    let state = app.private.state();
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
    let terminal = is_terminal_state(state);
    let waiting = state == "waiting_approval" || (pending.is_some() && !terminal);
    let mut builder = TimelineBuilder::new(&app.private.prompt, created_at, terminal, waiting, &[]);
    for record in &app.private.records {
        builder.apply_record(record);
    }
    builder
}
