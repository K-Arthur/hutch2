//! Worker-side voice session lifecycle: start lazily on explicit user action,
//! stream session SSE events into the app, apply controls and release on stop.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};

use crate::api_voice;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::Problem;
use crate::sse::{SseEvent, pump_events};

use super::poll::WorkerState;

#[derive(Default)]
pub(super) struct VoiceWorkerState {
    session_id: Option<String>,
    session_mode: String,
    ptt_held: bool,
    stop: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
}

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::VoiceStart { session_mode } => {
            start_session(client, tx, &mut work.voice, session_mode);
        }
        WorkerCommand::VoiceStop => stop(client, tx, &mut work.voice),
        WorkerCommand::VoicePushToTalk { held } => {
            push_to_talk(client, tx, &mut work.voice, *held);
        }
        WorkerCommand::VoiceMute { muted } => mute(client, tx, &work.voice, *muted),
        WorkerCommand::VoiceInterrupt => interrupt(client, tx, &work.voice),
        _ => return false,
    }
    true
}

fn start_session(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    voice: &mut VoiceWorkerState,
    session_mode: &str,
) {
    if let Some(id) = voice.session_id.take() {
        stop_stream(voice);
        let _ = api_voice::stop_session(client, &id);
    }
    let snapshot = match api_voice::start_session(client, session_mode) {
        Ok(snapshot) => snapshot,
        Err(problem) => {
            let _ = tx.send(AppEvent::VoiceStarted(Err(problem)));
            return;
        }
    };
    let Some(session_id) = snapshot
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        let problem = Problem::new(
            0,
            "voice_invalid_response",
            "the daemon session snapshot had no session_id",
        );
        let _ = tx.send(AppEvent::VoiceStarted(Err(problem)));
        return;
    };
    voice.session_id = Some(session_id.clone());
    voice.session_mode = session_mode.to_string();
    voice.ptt_held = false;
    spawn_stream(client.clone(), tx.clone(), session_id, voice);
    let _ = tx.send(AppEvent::VoiceStarted(Ok(snapshot)));
}

fn stop(client: &DaemonClient, tx: &Sender<AppEvent>, voice: &mut VoiceWorkerState) {
    stop_stream(voice);
    voice.ptt_held = false;
    voice.session_mode.clear();
    let result = match voice.session_id.take() {
        Some(id) => match api_voice::stop_session(client, &id) {
            Ok(value) => Ok(value),
            Err(problem) if problem.code == "voice_session_not_found" => {
                Ok(json!({ "stopped": true, "session_id": id }))
            }
            Err(problem) => Err(problem),
        },
        None => Ok(json!({ "stopped": false })),
    };
    let _ = tx.send(AppEvent::VoiceStopped(result));
}

fn push_to_talk(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    voice: &mut VoiceWorkerState,
    held: bool,
) {
    if held {
        if voice.session_id.is_none() {
            start_session(client, tx, voice, "push_to_talk");
        }
        let Some(id) = voice.session_id.clone() else {
            return;
        };
        if voice.session_mode != "push_to_talk" {
            match api_voice::set_mode(client, &id, "push_to_talk") {
                Ok(_) => voice.session_mode = "push_to_talk".to_string(),
                Err(problem) => {
                    let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
                    return;
                }
            }
        }
        if voice.ptt_held {
            return;
        }
        match api_voice::talk(client, &id, true) {
            Ok(_) => voice.ptt_held = true,
            Err(problem) => {
                let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
            }
        }
        return;
    }
    if !voice.ptt_held {
        return;
    }
    voice.ptt_held = false;
    if let Some(id) = &voice.session_id
        && let Err(problem) = api_voice::talk(client, id, false)
    {
        let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
    }
}

fn mute(client: &DaemonClient, tx: &Sender<AppEvent>, voice: &VoiceWorkerState, muted: bool) {
    let Some(id) = &voice.session_id else {
        let problem = Problem::new(409, "voice_inactive", "start voice mode first");
        let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
        return;
    };
    if let Err(problem) = api_voice::mute(client, id, muted) {
        let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
    }
}

fn interrupt(client: &DaemonClient, tx: &Sender<AppEvent>, voice: &VoiceWorkerState) {
    let Some(id) = &voice.session_id else {
        let problem = Problem::new(409, "voice_inactive", "start voice mode first");
        let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
        return;
    };
    if let Err(problem) = api_voice::interrupt(client, id) {
        let _ = tx.send(AppEvent::VoiceAction(Err(problem)));
    }
}

fn spawn_stream(
    client: DaemonClient,
    tx: Sender<AppEvent>,
    session_id: String,
    voice: &mut VoiceWorkerState,
) {
    stop_stream(voice);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        let mut on_event = |event: SseEvent| {
            if let SseEvent::Voice { name, data } = event {
                let _ = tx.send(AppEvent::VoiceEvent { name, data });
            }
        };
        match api_voice::open_session_stream(&client, &session_id, 0) {
            Ok(mut stream) => {
                let failure = pump_events(&mut stream, &thread_stop, &mut on_event).err();
                if !thread_stop.load(Ordering::SeqCst) {
                    let message =
                        failure.unwrap_or_else(|| "the voice event stream closed".to_string());
                    let _ = tx.send(AppEvent::VoiceEvent {
                        name: "voice.transport".to_string(),
                        data: json!({ "message": message }),
                    });
                }
            }
            Err(problem) => {
                if !thread_stop.load(Ordering::SeqCst) {
                    let _ = tx.send(AppEvent::VoiceEvent {
                        name: "voice.transport".to_string(),
                        data: json!({ "message": problem.text() }),
                    });
                }
            }
        }
    });
    voice.stop = Some(stop);
    voice.handle = Some(handle);
}

fn stop_stream(voice: &mut VoiceWorkerState) {
    if let Some(stop) = voice.stop.take() {
        stop.store(true, Ordering::SeqCst);
    }
    if let Some(handle) = voice.handle.take() {
        let _ = handle.join();
    }
}

pub(super) fn shutdown(client: &DaemonClient, voice: &mut VoiceWorkerState) {
    stop_stream(voice);
    if let Some(id) = voice.session_id.take() {
        let _ = api_voice::stop_session(client, &id);
    }
    voice.ptt_held = false;
}
