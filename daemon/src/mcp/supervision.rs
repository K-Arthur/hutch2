//! Per-server supervision state, lazy slot lifecycle and idle reaper.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use super::connection::McpConnection;
use super::logs::LogBuffer;
use super::protocol::McpTool;

pub(super) struct Inner {
    pub slots: Mutex<HashMap<String, Arc<Slot>>>,
    pub stopped: AtomicBool,
}

pub(super) struct RunningServer {
    pub connection: McpConnection,
    pub config_stamp: String,
    pub pid: Option<u32>,
}

pub(super) struct SlotState {
    pub running: Option<RunningServer>,
    pub config_stamp: Option<String>,
    pub schemas: Option<Vec<McpTool>>,
    pub last_used: Option<Instant>,
    pub last_error: Option<String>,
    pub spawns: u64,
    pub reaper_active: bool,
    pub idle_timeout_s: f64,
    pub logs: Option<Arc<LogBuffer>>,
}

pub(super) struct Slot {
    pub state: Mutex<SlotState>,
    pub changed: Condvar,
}

impl Slot {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(SlotState {
                running: None,
                config_stamp: None,
                schemas: None,
                last_used: None,
                last_error: None,
                spawns: 0,
                reaper_active: false,
                idle_timeout_s: 120.0,
                logs: None,
            }),
            changed: Condvar::new(),
        }
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub(super) fn close_running(state: &mut SlotState) {
    if let Some(mut running) = state.running.take() {
        running.connection.close();
    }
    state.last_used = None;
}

pub(super) fn reaper_loop(inner: Weak<Inner>, slot: Arc<Slot>) {
    loop {
        let Some(inner) = inner.upgrade() else {
            finish_reaper(&slot);
            return;
        };
        let mut state = slot.lock();
        if inner.stopped.load(std::sync::atomic::Ordering::SeqCst) || state.running.is_none() {
            state.reaper_active = false;
            return;
        }
        let timeout = Duration::from_secs_f64(state.idle_timeout_s.max(0.01));
        let last = state.last_used.unwrap_or_else(Instant::now);
        let now = Instant::now();
        let deadline = last + timeout;
        if now >= deadline {
            close_running(&mut state);
            state.reaper_active = false;
            slot.changed.notify_all();
            return;
        }
        let wait = deadline - now;
        let (guard, _) = slot
            .changed
            .wait_timeout(state, wait)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        drop(guard);
    }
}

fn finish_reaper(slot: &Slot) {
    let mut state = slot.lock();
    state.reaper_active = false;
}
