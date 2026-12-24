use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Instant;

use super::runtime::{Shared, lock};
use super::state::{DaemonState, IntendedState};

pub(crate) fn spawn_health_thread(shared: Arc<Shared>) {
    thread::spawn(move || {
        let mut next = Instant::now() + shared.config.health_interval;
        loop {
            if shared.shutdown.load(Ordering::SeqCst) {
                break;
            }
            let now = Instant::now();
            if now >= next {
                health_pulse(&shared);
                next = Instant::now() + shared.config.health_interval;
                continue;
            }
            let state = lock(&shared.inner);
            if shared.changed.wait_timeout(state, next - now).is_err() {
                break;
            }
        }
    });
}

fn health_pulse(shared: &Arc<Shared>) {
    let Ok(_guard) = shared.operation.try_lock() else {
        return;
    };
    let ready = {
        let state = lock(&shared.inner);
        state.daemon == DaemonState::Ready && state.intended == IntendedState::Running
    };
    if !ready {
        return;
    }
    if let Err(error) = super::lifecycle::health_check_locked(shared) {
        shared.log.note(&format!("health check: {error}"));
    }
}
