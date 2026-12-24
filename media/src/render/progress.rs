//! Event-driven render progress parsing and timeout watchdog.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::CancelHandle;

pub struct ProgressClock {
    shared: Arc<(Mutex<ClockState>, Condvar)>,
    overall_deadline: Instant,
    no_progress: Duration,
}

struct ClockState {
    last_progress: Instant,
    done: bool,
}

impl ProgressClock {
    pub fn new(overall: Duration, no_progress: Duration) -> Self {
        let now = Instant::now();
        Self {
            shared: Arc::new((
                Mutex::new(ClockState {
                    last_progress: now,
                    done: false,
                }),
                Condvar::new(),
            )),
            overall_deadline: now + overall,
            no_progress,
        }
    }

    pub fn tick(&self) {
        let (lock, condvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|error| error.into_inner());
        state.last_progress = Instant::now();
        condvar.notify_all();
    }

    pub fn finish(&self) {
        let (lock, condvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|error| error.into_inner());
        state.done = true;
        condvar.notify_all();
    }

    pub fn spawn_watchdog(&self, cancel: CancelHandle) -> JoinHandle<()> {
        let shared = Arc::clone(&self.shared);
        let deadline = self.overall_deadline;
        let no_progress = self.no_progress;
        thread::spawn(move || watchdog_loop(shared, deadline, no_progress, cancel))
    }
}

fn watchdog_loop(
    shared: Arc<(Mutex<ClockState>, Condvar)>,
    overall_deadline: Instant,
    no_progress: Duration,
    cancel: CancelHandle,
) {
    let (lock, condvar) = &*shared;
    let mut state = lock.lock().unwrap_or_else(|error| error.into_inner());
    while !state.done {
        let now = Instant::now();
        let overall_remaining = overall_deadline.saturating_duration_since(now);
        let progress_deadline = state.last_progress + no_progress;
        let progress_remaining = progress_deadline.saturating_duration_since(now);
        if overall_remaining.is_zero() {
            drop(state);
            cancel.cancel("engine_timeout");
            return;
        }
        if progress_remaining.is_zero() {
            drop(state);
            cancel.cancel("no_progress_timeout");
            return;
        }
        let wait = overall_remaining.min(progress_remaining);
        let (guard, _) = condvar
            .wait_timeout(state, wait)
            .unwrap_or_else(|error| error.into_inner());
        state = guard;
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProgressSample {
    pub progress_us: u64,
    pub fps: Option<f64>,
    pub speed: Option<f64>,
}

#[derive(Debug, Default)]
pub struct ProgressParser {
    out_time_us: Option<u64>,
    fps: Option<f64>,
    speed: Option<f64>,
}

impl ProgressParser {
    pub fn feed_line(&mut self, line: &str) -> Option<ProgressSample> {
        let trimmed = line.trim();
        let (key, value) = trimmed.split_once('=')?;
        match key {
            "out_time_us" => {
                if let Ok(parsed) = value.trim().parse::<i64>()
                    && parsed >= 0
                {
                    self.out_time_us = Some(parsed as u64);
                }
            }
            "fps" => {
                self.fps = value
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
            }
            "speed" => self.speed = parse_speed(value),
            "progress" => {
                let sample = ProgressSample {
                    progress_us: self.out_time_us.take().unwrap_or(0),
                    fps: self.fps.take(),
                    speed: self.speed.take(),
                };
                return Some(sample);
            }
            _ => {}
        }
        None
    }
}

fn parse_speed(value: &str) -> Option<f64> {
    let trimmed = value.trim().trim_end_matches('x');
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|speed| speed.is_finite() && *speed > 0.0)
}
