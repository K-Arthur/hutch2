//! Event-driven idle session reaper. Spawns one condvar waiter only while a
//! voice session is active; exits immediately on stop or shutdown so idle CPU
//! and thread count stay at zero.

use std::sync::{Arc, Weak};
use std::time::Duration;

use crate::voice::VoiceService;
use crate::voice::session::IDLE_TIMEOUT;
use crate::voice::state::VoiceState;

use super::lock;

pub(super) fn idle_timeout() -> Option<Duration> {
    match std::env::var("HUTCH_VOICE_IDLE_TIMEOUT_MS") {
        Ok(value) => match value.trim().parse::<u64>() {
            Ok(0) => None,
            Ok(ms) => Some(Duration::from_millis(ms)),
            Err(_) => Some(IDLE_TIMEOUT),
        },
        Err(_) => Some(IDLE_TIMEOUT),
    }
}

pub(super) fn spawn_idle_reaper(service: &Arc<VoiceService>, session_id: String) {
    let Some(timeout) = idle_timeout() else {
        return;
    };
    spawn_idle_reaper_with(service, session_id, timeout);
}

fn spawn_idle_reaper_with(service: &Arc<VoiceService>, session_id: String, timeout: Duration) {
    let weak = Arc::downgrade(service);
    std::thread::spawn(move || reap_loop(weak, session_id, timeout));
}

fn reap_loop(weak: Weak<VoiceService>, session_id: String, timeout: Duration) {
    loop {
        let Some(service) = weak.upgrade() else {
            return;
        };
        let inner = lock(&service.inner);
        if inner.shutting_down {
            return;
        }
        let Some(session) = inner.session.as_ref() else {
            return;
        };
        if session.id != session_id {
            return;
        }
        let idle_eligible = matches!(session.state(), VoiceState::Listening | VoiceState::Error)
            && session.run_id.is_none();
        let wait_for = if idle_eligible {
            let elapsed = session.last_activity.elapsed();
            if elapsed >= timeout {
                drop(inner);
                let _ = service.stop_session(&session_id);
                return;
            }
            timeout.saturating_sub(elapsed)
        } else {
            timeout
        };
        let (guard, _) = service
            .changed
            .wait_timeout(inner, wait_for)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        drop(guard);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::StartVoiceRequest;

    #[test]
    fn idle_reaper_stops_abandoned_session_without_polling() {
        let app_data =
            std::env::temp_dir().join(format!("hutch-voice-idle-{}", std::process::id()));
        let service = Arc::new(VoiceService::new(app_data));
        let request = StartVoiceRequest {
            mode: "local".to_string(),
            session_mode: None,
            bot_id: "default".to_string(),
            private: false,
            voice: None,
            asr_model: None,
            tts_model: None,
            device_in: None,
            device_out: None,
            provider: None,
            model: None,
            barge_in: true,
        };
        let (id, _) = service
            .insert_session("hands_free", &request, None)
            .expect("insert");
        spawn_idle_reaper_with(&service, id.clone(), Duration::from_millis(60));
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if service.snapshot(&id).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("abandoned voice session was not reaped");
    }
}
