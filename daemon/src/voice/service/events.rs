//! Host event intake, assistant-text streaming and run-ended handling.

use std::sync::Arc;

use crate::voice::session::ActiveSession;
use crate::voice::state::VoiceState;
use crate::voice::{VoiceService, protocol};

use super::lock;
use super::turns::{
    PostAction, apply_cancelled, apply_error, apply_first_audio, apply_session_started,
    apply_tts_started, complete_interrupt_locked, finish_run_text, handle_barge_in, handle_final,
    handle_playback_finished,
};

impl VoiceService {
    pub(super) fn handle_host_line(self: &Arc<Self>, session_id: &str, line: &str) {
        match protocol::parse_host_event(line) {
            Ok(event) => self.handle_host_event(session_id, event),
            Err(error) => eprintln!("hutch voice: invalid host event: {error}"),
        }
    }

    pub(super) fn handle_host_closed(self: &Arc<Self>, session_id: &str) {
        let (host, run_id) = {
            let mut inner = lock(&self.inner);
            let Some(session) = inner.session.as_mut() else {
                return;
            };
            if session.id != session_id {
                return;
            }
            let host = session.host.take();
            let run_id = session.run_id.clone();
            if session.started {
                session.fail(
                    "voice_host_disconnected",
                    "the voice host exited unexpectedly",
                );
            } else {
                session.machine.on_error(
                    "voice_host_disconnected",
                    "the voice host exited before it finished starting",
                );
                session.publish_error(
                    "voice_host_disconnected",
                    "the voice host exited before it finished starting",
                );
                session.publish_state();
            }
            inner.engine_running = false;
            (host, run_id)
        };
        if let Some(host) = host {
            host.background_stop();
        }
        if let Some(run_id) = run_id
            && let Some(bridge) = self.run_host()
        {
            let _ = bridge.cancel_voice_run(&run_id);
        }
        self.changed.notify_all();
    }

    fn handle_host_event(self: &Arc<Self>, session_id: &str, event: protocol::HostEvent) {
        let mut actions = Vec::new();
        {
            let mut inner = lock(&self.inner);
            if let protocol::HostEventKind::Ready { engine_version, .. } = &event.kind {
                inner.engine_version = Some(engine_version.clone());
                inner.engine_running = true;
            }
            let Some(session) = inner.session.as_mut() else {
                return;
            };
            if session.id != session_id {
                return;
            }
            apply_event(session, event, &mut actions);
        }
        self.changed.notify_all();
        for action in actions {
            self.run_action(action);
        }
    }

    pub fn on_assistant_text(self: &Arc<Self>, run_id: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut inner = lock(&self.inner);
        let Some(session) = inner.session.as_mut() else {
            return;
        };
        if session.run_id.as_deref() != Some(run_id) {
            return;
        }
        if matches!(
            session.state(),
            VoiceState::Interrupted | VoiceState::Error | VoiceState::Idle
        ) {
            return;
        }
        let epoch = session.epoch();
        if !session.speak_open {
            let line = protocol::speak_start(&session.id, epoch, run_id);
            if let Err(error) = session.send(line) {
                session.fail("voice_host_io", &error);
                return;
            }
            session.speak_open = true;
            session.text_sent = true;
            session.utterance_id = Some(run_id.to_string());
        }
        let line = protocol::speak_text(&session.id, epoch, text, false);
        if let Err(error) = session.send(line) {
            session.fail("voice_host_io", &error);
            return;
        }
        session.touch();
    }

    pub fn on_run_ended(self: &Arc<Self>, run_id: &str) {
        self.on_run_ended_with_error(run_id, None);
    }

    pub fn on_run_ended_with_error(self: &Arc<Self>, run_id: &str, failure: Option<(&str, &str)>) {
        let mut actions = Vec::new();
        {
            let mut inner = lock(&self.inner);
            let Some(session) = inner.session.as_mut() else {
                return;
            };
            if session.run_id.as_deref() != Some(run_id) || session.run_ended {
                return;
            }
            session.run_ended = true;
            session.touch();
            match session.state() {
                VoiceState::Interrupted => {
                    if let Some(request) = complete_interrupt_locked(session) {
                        actions.push(PostAction::StartRun(request));
                    }
                }
                VoiceState::Thinking if !session.text_sent && failure.is_some() => {
                    if let Some((code, message)) = failure {
                        session.fail(code, message);
                    }
                }
                VoiceState::Thinking | VoiceState::Speaking => finish_run_text(session, run_id),
                _ => {}
            }
        }
        self.changed.notify_all();
        for action in actions {
            self.run_action(action);
        }
    }
}

fn apply_event(
    session: &mut ActiveSession,
    event: protocol::HostEvent,
    actions: &mut Vec<PostAction>,
) {
    let epoch = event.epoch;
    match event.kind {
        protocol::HostEventKind::Ready { .. } => {}
        protocol::HostEventKind::SessionStarted {
            device_in,
            device_out,
            ..
        } => apply_session_started(session, device_in, device_out),
        protocol::HostEventKind::VadSpeechStart { .. }
        | protocol::HostEventKind::VadSpeechEnd { .. } => session.touch(),
        protocol::HostEventKind::SttPartial { text, .. } => {
            if epoch == session.epoch() {
                session.publish_partial(&text);
                session.touch();
            }
        }
        protocol::HostEventKind::SttFinal { text, .. } => {
            if epoch == session.epoch() {
                handle_final(session, text.trim().to_string(), actions);
            }
        }
        protocol::HostEventKind::TtsStarted { utterance_id, .. } => {
            apply_tts_started(session, epoch, utterance_id)
        }
        protocol::HostEventKind::AudioFirstFrame { utterance_id, .. } => {
            apply_first_audio(session, epoch, utterance_id)
        }
        protocol::HostEventKind::PlaybackFinished { utterance_id, .. } => {
            handle_playback_finished(session, epoch, &utterance_id)
        }
        protocol::HostEventKind::BargeIn { .. } => handle_barge_in(session, epoch, actions),
        protocol::HostEventKind::Cancelled { .. } => apply_cancelled(session, epoch, actions),
        protocol::HostEventKind::Level { rms } => {
            if epoch == session.epoch() {
                session.publish_level(rms);
            }
        }
        protocol::HostEventKind::Error { code, message, .. } => {
            apply_error(session, &code, &message, actions)
        }
        protocol::HostEventKind::Unknown(_) => {}
    }
}
