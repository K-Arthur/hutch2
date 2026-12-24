//! Render host process control and daemon-side timeout watchdog.

use std::io::Write;
use std::process::{Child, ChildStdin};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const CANCEL_GRACE_MS: u64 = 750;

#[derive(Clone)]
pub struct HostControl {
    inner: Arc<HostControlInner>,
}

struct HostControlInner {
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    done: Mutex<bool>,
    done_signal: Condvar,
    reason: Mutex<Option<String>>,
}

impl HostControl {
    pub(super) fn new(child: Child, stdin: ChildStdin) -> Self {
        Self {
            inner: Arc::new(HostControlInner {
                child: Mutex::new(Some(child)),
                stdin: Mutex::new(Some(stdin)),
                done: Mutex::new(false),
                done_signal: Condvar::new(),
                reason: Mutex::new(None),
            }),
        }
    }

    pub fn cancel(&self, reason: &str) {
        {
            let mut slot = lock(&self.inner.reason);
            if slot.is_none() {
                *slot = Some(reason.to_string());
            }
        }
        if let Some(mut stdin) = lock(&self.inner.stdin).take() {
            let _ = writeln!(stdin, "{{\"cmd\":\"cancel\"}}");
            let _ = stdin.flush();
        }
        let clone = self.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_millis(CANCEL_GRACE_MS);
            let mut done = lock(&clone.inner.done);
            while !*done {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let (guard, _) = clone
                    .inner
                    .done_signal
                    .wait_timeout(done, remaining)
                    .unwrap_or_else(|error| error.into_inner());
                done = guard;
            }
            if !*done {
                drop(done);
                clone.kill_now();
            }
        });
    }

    pub fn kill_now(&self) {
        let mut guard = lock(&self.inner.child);
        if let Some(mut child) = guard.take() {
            crate::media::host::kill_tree(&mut child);
        }
    }

    pub(super) fn mark_done(&self) {
        *lock(&self.inner.done) = true;
        self.inner.done_signal.notify_all();
        lock(&self.inner.stdin).take();
    }

    pub(super) fn take_child(&self) -> Option<Child> {
        lock(&self.inner.child).take()
    }

    pub fn reason(&self) -> Option<String> {
        lock(&self.inner.reason).clone()
    }
}

impl Drop for HostControlInner {
    fn drop(&mut self) {
        if let Some(mut child) = lock(&self.child).take() {
            crate::media::host::kill_tree(&mut child);
        }
    }
}

pub(super) struct Watchdog {
    shared: Arc<(Mutex<WatchState>, Condvar)>,
    overall_deadline: Instant,
    no_progress: Duration,
}

struct WatchState {
    last_progress: Instant,
    done: bool,
}

impl Watchdog {
    pub(super) fn new(overall_ms: u64, no_progress_ms: u64) -> Self {
        let now = Instant::now();
        Self {
            shared: Arc::new((
                Mutex::new(WatchState {
                    last_progress: now,
                    done: false,
                }),
                Condvar::new(),
            )),
            overall_deadline: now + Duration::from_millis(overall_ms),
            no_progress: Duration::from_millis(no_progress_ms),
        }
    }

    pub(super) fn tick(&self) {
        let (state_lock, condvar) = &*self.shared;
        state_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .last_progress = Instant::now();
        condvar.notify_all();
    }

    pub(super) fn finish(&self) {
        let (state_lock, condvar) = &*self.shared;
        state_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .done = true;
        condvar.notify_all();
    }

    pub(super) fn spawn(&self, control: HostControl) -> thread::JoinHandle<()> {
        let shared = Arc::clone(&self.shared);
        let deadline = self.overall_deadline;
        let no_progress = self.no_progress;
        thread::spawn(move || {
            let (state_lock, condvar) = &*shared;
            let mut state = state_lock.lock().unwrap_or_else(|error| error.into_inner());
            while !state.done {
                let now = Instant::now();
                let overall_remaining = deadline.saturating_duration_since(now);
                let progress_remaining =
                    (state.last_progress + no_progress).saturating_duration_since(now);
                if overall_remaining.is_zero() {
                    drop(state);
                    control.cancel("engine_timeout");
                    return;
                }
                if progress_remaining.is_zero() {
                    drop(state);
                    control.cancel("no_progress_timeout");
                    return;
                }
                let wait = overall_remaining.min(progress_remaining);
                let (guard, _) = condvar
                    .wait_timeout(state, wait)
                    .unwrap_or_else(|error| error.into_inner());
                state = guard;
            }
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
