//! Background wiring the channel sets up at start: voice observers, the
//! account refresh loop and the conversation dispatcher.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{ChannelState, ingest, lock, voice};

pub(super) fn attach_voice(state: &Arc<ChannelState>) {
    let store = &state.store;
    let ingest = &state.ingest;
    state.voice.attach_runs(Arc::new(voice::ChannelVoiceRuns {
        state: Arc::downgrade(state),
    }));
    let weak_text = Arc::downgrade(&state.voice);
    let weak_ended = weak_text.clone();
    ingest.set_voice_observer(Some(ingest::IngestVoiceObserver {
        text: Arc::new(move |run_id, text| {
            if let Some(service) = weak_text.upgrade() {
                service.on_assistant_text(run_id, text);
            }
        }),
        ended: Arc::new(move |run_id| {
            if let Some(service) = weak_ended.upgrade() {
                service.on_run_ended(run_id);
            }
        }),
    }));
    let weak_store = Arc::downgrade(&state.voice);
    store.on_append(Arc::new(move |record| {
        if record.get("type").and_then(crate::json::Json::as_str) == Some("run.ended")
            && let Some(run_id) = record.get("run_id").and_then(crate::json::Json::as_str)
            && let Some(service) = weak_store.upgrade()
        {
            let failure = voice::extract_run_failure(record);
            service.on_run_ended_with_error(
                run_id,
                failure
                    .as_ref()
                    .map(|(code, msg)| (code.as_str(), msg.as_str())),
            );
        }
    }));
}

pub(super) fn spawn_account_refresh(state: &Arc<ChannelState>) {
    let weak: Weak<ChannelState> = Arc::downgrade(state);
    let _ = std::thread::Builder::new()
        .name("hutch-account-refresh".to_string())
        .spawn(move || {
            loop {
                for _ in 0..crate::account::REFRESH_INTERVAL_SECONDS {
                    let Some(strong) = weak.upgrade() else {
                        return;
                    };
                    if strong.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    drop(strong);
                    std::thread::sleep(Duration::from_secs(1));
                }
                let Some(strong) = weak.upgrade() else {
                    return;
                };
                if strong.stop.load(Ordering::SeqCst) {
                    return;
                }
                let push = {
                    let supervisor = lock(&strong.supervisor);
                    supervisor.push()
                };
                if matches!(push.account().current_link(), Ok(Some(_))) {
                    let _ = push.refresh_account();
                }
                drop(strong);
            }
        });
}

pub(super) fn start_conversations(state: &Arc<ChannelState>) -> std::io::Result<JoinHandle<()>> {
    let runner = Arc::new(super::conversation_runner::ChannelRunner {
        state: Arc::downgrade(state),
    });
    state
        .conversations
        .start(runner)
        .map_err(std::io::Error::other)
}
