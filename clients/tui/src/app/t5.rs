use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::work::chats::detail_private;
use crate::work::feed::{FeedCard, build_cards, next_look};
use crate::work::files::load_deliverables;
use crate::work::providers::{apply_key_records, load_providers_view};
use crate::work::routines::{build_routines, load_store_records, load_watchers};
use crate::work::time::now_secs;

impl App {
    pub fn current_epoch_secs(&self) -> i64 {
        self.work.clock_override.unwrap_or_else(now_secs)
    }

    fn remember_t5_return(&mut self) {
        if !matches!(
            self.screen,
            Screen::Settings
                | Screen::Providers
                | Screen::Themes
                | Screen::Computer
                | Screen::Routines
                | Screen::Files
                | Screen::Feed
        ) {
            self.work.return_screen = self.screen;
        }
    }

    pub fn switch_settings_tab(&mut self, tab: usize) {
        match tab {
            1 => self.open_settings(),
            2 => self.open_models(),
            3 => self.open_providers(),
            4 => self.open_themes(),
            5 => {
                self.open_activity();
                self.work.activity_focus = crate::work::ActivityPane::Rules;
                self.focus = Focus::RulesList;
            }
            6 => self.open_computer(),
            _ => {}
        }
    }

    pub fn open_feed(&mut self) {
        self.remember_t5_return();
        self.screen = Screen::Feed;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.feed_why_open = false;
        self.work.feed_why_scroll = 0;
        self.refresh_feed_local();
        self.clamp_feed_selection();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshBrief);
            let _ = tx.send(WorkerCommand::RefreshFeedInstructions);
            let _ = tx.send(WorkerCommand::RefreshSpend);
        }
        self.dirty = true;
    }

    pub fn refresh_feed_local(&mut self) {
        self.refresh_store_records();
        self.work.feed_watchers = load_watchers(&self.app_data);
        self.work.feed_next_look = Some(next_look(&self.app_data, self.current_epoch_secs()));
    }

    fn refresh_store_records(&mut self) {
        match load_store_records(&self.app_data) {
            Ok(records) => {
                self.work.store_records = records;
                self.work.store_records_error = None;
            }
            Err(error) => {
                self.work.store_records.clear();
                self.work.store_records_error = Some(error);
            }
        }
    }

    pub(crate) fn clamp_feed_selection(&mut self) {
        let count = self.feed_cards().len();
        self.work.feed_selected = self.work.feed_selected.min(count.saturating_sub(1));
    }

    pub fn feed_cards(&self) -> Vec<FeedCard> {
        let Some(brief) = &self.work.brief else {
            return Vec::new();
        };
        build_cards(brief, |run_id| self.feed_private_run(run_id))
    }

    pub fn feed_private_run(&self, run_id: &str) -> bool {
        self.runs.iter().any(|run| run.id == run_id && run.private)
            || self.work.details.get(run_id).is_some_and(detail_private)
    }

    pub fn feed_selected_card(&self) -> Option<FeedCard> {
        self.feed_cards().get(self.work.feed_selected).cloned()
    }

    pub fn open_routines(&mut self) {
        self.open_routines_at(now_secs());
    }

    pub fn open_routines_at(&mut self, now_epoch: i64) {
        self.remember_t5_return();
        self.screen = Screen::Routines;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.refresh_store_records();
        self.work.routines_watchers = load_watchers(&self.app_data);
        self.refresh_routines_view_at(now_epoch);
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshRoutines);
        }
        self.dirty = true;
    }

    pub fn refresh_routines_view(&mut self) {
        self.refresh_routines_view_at(self.current_epoch_secs());
    }

    pub fn toggle_routine_pause(&mut self) {
        let Some(routine) = self.work.routines.get(self.work.routines_selected).cloned() else {
            self.set_notice("no routine selected");
            return;
        };
        if routine.kind == crate::work::routines::RoutineKind::Routine {
            self.toggle_routine_file(&routine);
            return;
        }
        let Some(bot) = self.bot_by_id(&routine.bot_id).cloned() else {
            self.set_notice(format!(
                "bot {} is not in the channel snapshot; nothing changed",
                routine.bot_id
            ));
            return;
        };
        if !bot.configured {
            self.set_notice("blocked: configure this assistant before pausing its routines");
            return;
        }
        let next = !bot.paused;
        let notice = if next {
            format!("pausing {}", bot.name)
        } else {
            format!("resuming {}", bot.name)
        };
        self.dispatch_patch_bot(&bot.id, serde_json::json!({ "paused": next }), &notice);
    }

    fn refresh_routines_view_at(&mut self, now_epoch: i64) {
        let mut all = build_routines(
            &self.bots,
            &self.work.store_records,
            &self.work.routines_watchers,
            now_epoch,
        );
        let files = crate::work::routines::file_rows(&self.work.routine_files, &self.bots);
        all.extend(files);
        self.work.routines = crate::work::routines::filter_rows(&all, self.work.routines_filter);
        self.work.routines_all = all;
        let count = self.work.routines.len();
        self.work.routines_selected = self.work.routines_selected.min(count.saturating_sub(1));
    }

    pub fn open_files(&mut self) {
        self.remember_t5_return();
        self.screen = Screen::Files;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.refresh_files();
        self.dirty = true;
    }

    pub fn refresh_files(&mut self) {
        match load_deliverables(&self.app_data) {
            Ok(items) => {
                self.work.deliverables = items;
                self.work.deliverables_error = None;
            }
            Err(error) => {
                self.work.deliverables.clear();
                self.work.deliverables_error = Some(error);
            }
        }
        let count = self.work.deliverables.len();
        self.work.files_selected = self.work.files_selected.min(count.saturating_sub(1));
    }

    pub fn open_deliverable(&mut self) {
        if self.work.deliverables.is_empty() {
            self.set_notice("no deliverable to open");
            return;
        }
        let index = self
            .work
            .files_selected
            .min(self.work.deliverables.len() - 1);
        self.work.files_selected = index;
        self.overlay = Overlay::Deliverable { index, scroll: 0 };
    }

    pub fn open_settings(&mut self) {
        self.remember_t5_return();
        self.screen = Screen::Settings;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.settings_selected = 0;
        self.work.settings_caps_edit = None;
        self.work.settings_batch_pending = None;
        self.refresh_batch_setting();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshSettings);
        }
        self.dirty = true;
    }

    pub fn open_providers(&mut self) {
        self.remember_t5_return();
        self.screen = Screen::Providers;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.providers_selected = 0;
        self.work.providers_scroll = 0;
        self.refresh_providers_view();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshProviders);
        }
        self.dirty = true;
    }

    pub fn refresh_providers_view(&mut self) {
        let fallback = self.model_bot().and_then(|bot| bot.model.clone());
        let mut view = load_providers_view(&self.app_data, &self.active_bot_id, fallback.as_ref());
        apply_key_records(&mut view, self.providers.as_ref());
        let count = view.providers.len();
        self.work.providers_selected = self.work.providers_selected.min(count.saturating_sub(1));
        self.work.providers_view = Some(view);
    }

    pub fn open_themes(&mut self) {
        self.remember_t5_return();
        self.screen = Screen::Themes;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.work.t6.themes_filtering = false;
        self.work.t6.themes_filter.clear();
        self.work.themes_selected = self.theme_index.min(self.themes.len().saturating_sub(1));
        self.dirty = true;
    }

    pub fn feed_move(&mut self, delta: isize) {
        let count = self.feed_cards().len();
        self.work.feed_selected = move_index(self.work.feed_selected, delta, count);
        self.work.feed_why_scroll = 0;
    }

    pub fn feed_why_scroll_by(&mut self, delta: isize) {
        if delta < 0 {
            self.work.feed_why_scroll = self
                .work
                .feed_why_scroll
                .saturating_sub(delta.unsigned_abs());
        } else {
            self.work.feed_why_scroll = self.work.feed_why_scroll.saturating_add(delta as usize);
        }
    }

    pub fn themes_commit(&mut self) {
        let index = self
            .work
            .themes_selected
            .min(self.themes.len().saturating_sub(1));
        self.apply_theme(index, true);
    }

    pub fn themes_move(&mut self, delta: isize) {
        if self.themes.is_empty() {
            return;
        }
        let last = self.themes.len() - 1;
        let current = self.work.themes_selected.min(last);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            (current + delta as usize).min(last)
        };
        self.work.themes_selected = next;
    }

    pub fn providers_move(&mut self, delta: isize) {
        let count = self
            .work
            .providers_view
            .as_ref()
            .map(|view| view.providers.len())
            .unwrap_or(0);
        self.work.providers_selected = move_index(self.work.providers_selected, delta, count);
        self.work.providers_scroll = 0;
    }

    pub fn providers_scroll_by(&mut self, delta: isize) {
        if delta < 0 {
            self.work.providers_scroll = self
                .work
                .providers_scroll
                .saturating_sub(delta.unsigned_abs());
        } else {
            self.work.providers_scroll = self.work.providers_scroll.saturating_add(delta as usize);
        }
    }

    pub fn provider_detail(&mut self) {
        let Some(view) = self.work.providers_view.as_ref() else {
            self.set_notice("provider metadata is not loaded");
            return;
        };
        let Some(provider) = view.providers.get(self.work.providers_selected) else {
            self.set_notice("no configured provider to open");
            return;
        };
        let mut lines = vec![
            format!("provider: {} ({})", provider.name, provider.id),
            format!("kind: {}", provider.kind),
            format!("api base: {}", provider.api_base),
            format!("auth method: {}", provider.auth_method),
            format!("key reference: {}", provider.key_label()),
            format!("zdr: {}", provider.zdr_label()),
        ];
        if !provider.zdr_scope.trim().is_empty() {
            lines.push(format!("zdr scope: {}", provider.zdr_scope));
        }
        lines.push(format!("models: {}", provider.models.join(", ")));
        for key in &provider.bot_keys {
            lines.push(format!(
                "bot {} · key {} · provider limit {} · {} · hutch cap {}",
                key.bot_id,
                key.key_ref,
                format_limit(key.provider_spend_limit_usd),
                key.limit_enforced_by,
                format_limit(key.hutch_cap_usd)
            ));
        }
        lines.push(
            "credential actions: press t to test the stored key, x to remove it through the daemon"
                .to_string(),
        );
        self.overlay = Overlay::Source {
            title: format!("Provider · {}", provider.name),
            lines,
            scroll: 0,
        };
    }

    pub fn routines_move(&mut self, delta: isize) {
        let count = self.work.routines.len();
        self.work.routines_selected = move_index(self.work.routines_selected, delta, count);
    }

    pub fn files_move(&mut self, delta: isize) {
        let count = self.work.deliverables.len();
        self.work.files_selected = move_index(self.work.files_selected, delta, count);
    }
}

fn move_index(index: usize, delta: isize, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let last = count - 1;
    let current = index.min(last);
    if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        (current + delta as usize).min(last)
    }
}

fn format_limit(value: Option<f64>) -> String {
    value
        .map(|amount| format!("${amount:.2}"))
        .unwrap_or_else(|| "not recorded".to_string())
}
