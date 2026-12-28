use serde_json::Value;

use crate::app::App;
use crate::events::AppEvent;
use crate::model::{Problem, RunDetail};
use crate::work::motion::PERF_STREAM_CHUNK_MS;

impl App {
    pub(super) fn route_run_detail(&mut self, run_id: String, result: Result<RunDetail, Problem>) {
        if self.private.run_id() == Some(run_id.as_str()) {
            self.apply_private_detail(run_id, result);
        } else {
            self.apply_run_detail_event(run_id, result);
        }
    }

    pub(super) fn is_stream_text_record(value: &Value) -> bool {
        value.get("record_kind").and_then(Value::as_str) == Some("unmapped")
            && value
                .pointer("/raw/params/update/sessionUpdate")
                .and_then(Value::as_str)
                == Some("agent_message_chunk")
    }

    pub(super) fn defer_stream_event(&mut self, event: &AppEvent) -> bool {
        let AppEvent::SseRecord(value) = event else {
            return false;
        };
        if !Self::is_stream_text_record(value) {
            return false;
        }
        if self.deferred_stream_since.is_none() {
            self.deferred_stream_since = Some(self.motion_time_ms);
        }
        self.deferred_stream.push(value.clone());
        true
    }

    pub(super) fn flush_stream_before(&mut self, event: &AppEvent) {
        if self.deferred_stream.is_empty() {
            return;
        }
        if matches!(event, AppEvent::SseRecord(value) if Self::is_stream_text_record(value)) {
            return;
        }
        self.flush_deferred_stream();
    }

    pub fn flush_deferred_stream(&mut self) {
        if self.deferred_stream.is_empty() {
            return;
        }
        let records = std::mem::take(&mut self.deferred_stream);
        self.deferred_stream_since = None;
        for value in records {
            if self.is_private_stream_value(&value) {
                self.apply_private_sse_record(&value);
            } else {
                self.apply_sse_record(&value);
            }
        }
        self.dirty = true;
    }

    pub(super) fn is_private_stream_value(&self, value: &Value) -> bool {
        self.private.run_id().is_some_and(|run_id| {
            value
                .get("run_id")
                .and_then(Value::as_str)
                .is_none_or(|id| id == run_id)
        }) && self.private.run.is_some()
    }

    pub(super) fn route_sse_record(&mut self, value: &Value) {
        if self.is_private_stream_value(value) {
            self.apply_private_sse_record(value);
            return;
        }
        let focused = self.focused_stream_approval();
        self.apply_sse_record(value);
        if let Some(id) = focused {
            self.refocus_stream_approval(&id);
        }
    }

    fn focused_stream_approval(&self) -> Option<String> {
        if self.focus != crate::app::Focus::Stream {
            return None;
        }
        self.with_timeline(|items| {
            let index = self.stream_focus.unwrap_or(items.len().saturating_sub(1));
            match items.get(index).map(|item| &item.kind) {
                Some(crate::transcript::ItemKind::Approval(id)) => Some(id.clone()),
                _ => None,
            }
        })
    }

    fn refocus_stream_approval(&mut self, id: &str) {
        let index = self.with_timeline(|items| {
            items.iter().position(|item| {
                matches!(&item.kind, crate::transcript::ItemKind::Approval(found) if found == id)
            })
        });
        if let Some(index) = index {
            self.focus = crate::app::Focus::Stream;
            self.stream_focus = Some(index);
        }
    }

    pub(super) fn route_sse_state(&mut self, value: &Value) {
        if self.is_private_stream_value(value) {
            self.apply_private_sse_state(value);
        } else {
            self.apply_sse_state(value);
        }
    }

    pub fn tick_motion(&mut self, now_ms: u64) {
        let before = self.motion_time_ms;
        self.motion_time_ms = now_ms;
        self.computer_recheck(now_ms);
        if !self.deferred_stream.is_empty()
            && self
                .deferred_stream_since
                .is_some_and(|since| now_ms >= since.saturating_add(PERF_STREAM_CHUNK_MS))
        {
            self.flush_deferred_stream();
        }
        if self.motion_active()
            && self.motion_running()
            && self.motion_visual_changed(before, now_ms)
        {
            self.dirty = true;
        }
    }

    fn motion_visual_changed(&self, before: u64, now: u64) -> bool {
        if self.working_presence() && self.unicode {
            let was = crate::work::motion::presence_cycle_char(true, true, before);
            let is = crate::work::motion::presence_cycle_char(true, true, now);
            if was != is {
                return true;
            }
        }
        if self.live_run_active()
            && crate::work::motion::cursor_visible(true, before)
                != crate::work::motion::cursor_visible(true, now)
        {
            return true;
        }
        self.approval_attention.values().any(|started| {
            crate::work::motion::approval_pulse_active(true, before, *started)
                != crate::work::motion::approval_pulse_active(true, now, *started)
        })
    }
}
