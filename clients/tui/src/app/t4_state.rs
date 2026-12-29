use crate::app::{App, Screen};
use crate::work::motion::{
    APPROVAL_PULSE_TOTAL_MS, CURSOR_BLINK_MS, DensityPreference, PERF_STREAM_CHUNK_MS,
    PRESENCE_FRAME_MS, approval_pulse_active,
};
use crate::work::preferences;
use crate::work::presence::Presence;

impl App {
    pub fn set_viewport(&mut self, width: usize, height: usize) {
        if self.viewport_width != width || self.viewport_height != height {
            self.viewport_width = width;
            self.viewport_height = height;
            self.dirty = true;
        }
    }

    pub fn set_motion_time(&mut self, now_ms: u64) {
        self.motion_time_ms = now_ms;
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        self.dirty = true;
    }

    pub fn motion_active(&self) -> bool {
        !self.reduced_motion && !self.performance_mode && !self.screen_reader_mode
    }

    pub fn load_screen_reader_preference(&mut self) {
        match preferences::load_screen_reader_mode(&self.app_data) {
            Ok(value) => self.screen_reader_mode = value,
            Err(error) => {
                self.screen_reader_mode = false;
                self.notice = Some(format!("screen reader preference unavailable: {error}"));
            }
        }
    }

    pub fn layout_compact_for(&self, width: usize, height: usize) -> bool {
        width < 100 || height < 30
    }

    pub fn compact_density_for(&self, width: usize, height: usize) -> bool {
        if self.performance_mode {
            return true;
        }
        match self.density {
            DensityPreference::Compact => true,
            DensityPreference::Full => false,
            DensityPreference::Auto => self.layout_compact_for(width, height),
        }
    }

    pub fn compact_density(&self) -> bool {
        self.compact_density_for(self.viewport_width, self.viewport_height)
    }

    pub fn toggle_density(&mut self) {
        let next = if self.compact_density() {
            DensityPreference::Full
        } else {
            DensityPreference::Compact
        };
        self.density = next;
        let label = match next {
            DensityPreference::Compact => "compact",
            DensityPreference::Full => "full",
            DensityPreference::Auto => "auto",
        };
        if self.performance_mode && next == DensityPreference::Full {
            self.set_notice(
                "performance mode holds compact density on; turn performance mode off for full",
            );
        } else {
            self.set_notice(format!("Density: {label}"));
        }
        self.dirty = true;
    }

    pub fn set_performance_mode(&mut self, on: bool, persist: bool) {
        self.performance_mode = on;
        if persist && !self.app_data.as_os_str().is_empty() {
            match preferences::save_performance_mode(&self.app_data, on) {
                Ok(()) => {
                    self.notice = Some(format!("Performance mode: {}", on_off(on)));
                }
                Err(error) => {
                    self.notice = Some(format!(
                        "Performance mode: {} · could not save: {error}",
                        on_off(on)
                    ));
                }
            }
        } else {
            self.notice = Some(format!("Performance mode: {}", on_off(on)));
        }
        if on {
            self.flush_deferred_stream();
        }
        self.dirty = true;
    }

    pub fn toggle_performance_mode(&mut self) {
        let next = !self.performance_mode;
        self.set_performance_mode(next, true);
    }

    pub fn load_performance_mode_preference(&mut self) {
        match preferences::load_performance_mode(&self.app_data) {
            Ok(Some(value)) => self.performance_mode = value,
            Ok(None) => {}
            Err(error) => {
                self.notice = Some(format!("performance preference unavailable: {error}"));
            }
        }
    }

    pub fn approval_pulse(&self, approval_id: &str) -> bool {
        let Some(started) = self.approval_attention.get(approval_id).copied() else {
            return false;
        };
        approval_pulse_active(self.motion_active(), self.motion_time_ms, started)
    }

    pub fn record_approval_attention(&mut self, approval_id: &str) {
        if self.performance_mode || self.reduced_motion || self.screen_reader_mode {
            return;
        }
        self.approval_attention
            .entry(approval_id.to_string())
            .or_insert(self.motion_time_ms);
    }

    pub fn working_presence(&self) -> bool {
        let private_working = self.screen == Screen::PrivateChat
            && matches!(
                self.private.state(),
                "running" | "starting" | "queued" | "waiting_approval"
            );
        let public_working = self
            .current_run
            .as_ref()
            .is_some_and(|run| matches!(run.state.as_str(), "running" | "starting" | "queued"));
        let bots_working = self
            .bots
            .iter()
            .any(|bot| self.presence_for_bot(&bot.id) == Presence::Working);
        private_working || public_working || bots_working
    }

    pub fn live_run_active(&self) -> bool {
        self.current_run.as_ref().is_some_and(|run| !run.terminal)
            || self.screen == Screen::PrivateChat && self.private.active_run().is_some()
            || self.screen == Screen::PrivateChat && self.private.sending
    }

    pub fn attention_active(&self) -> bool {
        self.approval_attention.values().any(|started| {
            self.motion_time_ms >= *started
                && self.motion_time_ms - *started < APPROVAL_PULSE_TOTAL_MS
        })
    }

    pub(super) fn motion_running(&self) -> bool {
        self.working_presence() || self.live_run_active() || self.attention_active()
    }

    pub fn next_redraw_deadline_ms(&self) -> Option<u64> {
        let now = self.motion_time_ms;
        let mut deadlines: Vec<u64> = Vec::new();
        if !self.deferred_stream.is_empty()
            && let Some(since) = self.deferred_stream_since
        {
            deadlines.push(since.saturating_add(PERF_STREAM_CHUNK_MS).max(now));
        }
        if self.motion_active() {
            if self.working_presence() {
                deadlines.push((now / PRESENCE_FRAME_MS + 1) * PRESENCE_FRAME_MS);
            }
            if self.live_run_active() {
                deadlines.push((now / CURSOR_BLINK_MS + 1) * CURSOR_BLINK_MS);
            }
            for started in self.approval_attention.values() {
                let end = started.saturating_add(APPROVAL_PULSE_TOTAL_MS);
                if now < end {
                    let step = 200u64;
                    let next = started + ((now - *started) / step + 1) * step;
                    deadlines.push(next.min(end));
                }
            }
        }
        if let Some(due) = self.computer_recheck_due_ms() {
            deadlines.push(due.max(now));
        }
        deadlines.into_iter().min()
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}
