//! Turn helpers: host-event handlers, barge-in/cancel completion and turn
//! start/cancel orchestration outside the service lock.

use std::sync::{Arc, Weak};
use std::time::Instant;

use crate::voice::session::{ActiveSession, CANCEL_TIMEOUT, PendingCancel};
use crate::voice::state::VoiceState;
use crate::voice::{VoiceRunHost, VoiceService, VoiceTurnRequest, protocol};

use super::lock;

pub(super) enum PostAction {
    StartRun(VoiceTurnRequest),
    CancelRun {
        session_id: String,
        run_id: String,
        epoch: u64,
    },
    CancelOnly(String),
}

impl VoiceService {
    pub(super) fn drive_cancel(self: &Arc<Self>, session_id: &str, run_id: &str, epoch: u64) {
        let Some(bridge) = self.run_host() else {
            self.complete_cancel(session_id, epoch);
            return;
        };
        if bridge.run_terminal(run_id) {
            self.complete_cancel(session_id, epoch);
            return;
        }
        let weak = Arc::downgrade(self);
        let weak_cancel = weak.clone();
        let sid = session_id.to_string();
        let rid = run_id.to_string();
        let watch_bridge = Arc::clone(&bridge);
        let watch_sid = sid.clone();
        let watch_rid = rid.clone();
        std::thread::spawn(move || {
            cancel_watch(weak_cancel, watch_bridge, watch_sid, watch_rid, epoch)
        });
        std::thread::spawn(move || {
            let _ = bridge.cancel_voice_run(&rid);
            if let Some(service) = weak.upgrade() {
                if bridge.run_terminal(&rid) {
                    service.complete_cancel(&sid, epoch);
                } else {
                    service.changed.notify_all();
                }
            }
        });
    }

    pub(super) fn complete_cancel(self: &Arc<Self>, session_id: &str, epoch: u64) {
        let mut action = None;
        {
            let mut inner = lock(&self.inner);
            if let Some(session) = inner.session.as_mut()
                && session.id == session_id
                && session.state() == VoiceState::Interrupted
                && session.epoch() == epoch
            {
                action = complete_interrupt_locked(session);
            }
        }
        self.changed.notify_all();
        if let Some(request) = action {
            self.start_turn(request);
        }
    }

    fn start_turn(self: &Arc<Self>, request: VoiceTurnRequest) {
        let Some(bridge) = self.run_host() else {
            self.fail_turn_start(
                &request,
                "voice_run_unavailable",
                "the run host is unavailable",
            );
            return;
        };
        match bridge.start_voice_run(request.clone()) {
            Ok(run_id) => {
                let orphan = {
                    let mut inner = lock(&self.inner);
                    let mut orphan = true;
                    if let Some(session) = inner.session.as_mut()
                        && session.id == request.session_id
                        && session.state() == VoiceState::Thinking
                        && session.epoch() == request.epoch
                    {
                        session.run_id = Some(run_id.clone());
                        session.run_ended = false;
                        orphan = false;
                    }
                    orphan
                };
                if orphan {
                    let _ = bridge.cancel_voice_run(&run_id);
                }
            }
            Err((_, code, message)) => self.fail_turn_start(&request, &code, &message),
        }
        self.changed.notify_all();
    }

    fn fail_turn_start(&self, request: &VoiceTurnRequest, code: &str, message: &str) {
        let mut inner = lock(&self.inner);
        if let Some(session) = inner.session.as_mut()
            && session.id == request.session_id
            && session.state() == VoiceState::Thinking
        {
            session.fail(code, message);
        }
    }

    pub(super) fn run_action(self: &Arc<Self>, action: PostAction) {
        match action {
            PostAction::StartRun(request) => self.start_turn(request),
            PostAction::CancelRun {
                session_id,
                run_id,
                epoch,
            } => self.drive_cancel(&session_id, &run_id, epoch),
            PostAction::CancelOnly(run_id) => {
                if let Some(bridge) = self.run_host() {
                    let _ = bridge.cancel_voice_run(&run_id);
                }
            }
        }
    }
}

pub(super) fn apply_session_started(
    session: &mut ActiveSession,
    device_in: Option<String>,
    device_out: Option<String>,
) {
    if let Some(value) = device_in {
        session.device_in = Some(value);
    }
    if let Some(value) = device_out {
        session.device_out = Some(value);
    }
    session.started = true;
    session.machine.session_ready();
    session.publish_state();
    session.touch();
}

pub(super) fn apply_tts_started(session: &mut ActiveSession, epoch: u64, utterance_id: String) {
    if epoch != session.epoch() {
        return;
    }
    session.tts_active = true;
    session.utterance_id = Some(utterance_id);
    if session.state() == VoiceState::Thinking {
        session.machine.set_detail("synthesizing");
        session.publish_state();
    }
    session.touch();
}

pub(super) fn apply_first_audio(session: &mut ActiveSession, epoch: u64, utterance_id: String) {
    if epoch == session.epoch() && session.machine.on_first_audio(epoch).is_ok() {
        session.tts_active = true;
        session.utterance_id = Some(utterance_id);
        session.publish_state();
        session.touch();
    }
}

pub(super) fn apply_cancelled(
    session: &mut ActiveSession,
    epoch: u64,
    actions: &mut Vec<PostAction>,
) {
    if epoch != session.epoch() {
        return;
    }
    session.tts_active = false;
    if session.state() == VoiceState::Interrupted
        && session.cancel_pending.is_none()
        && let Some(request) = complete_interrupt_locked(session)
    {
        actions.push(PostAction::StartRun(request));
    }
}

pub(super) fn apply_error(
    session: &mut ActiveSession,
    code: &str,
    message: &str,
    actions: &mut Vec<PostAction>,
) {
    session.fail(code, message);
    session.tts_active = false;
    if let Some(run_id) = session.run_id.clone() {
        actions.push(PostAction::CancelOnly(run_id));
    }
}

pub(super) fn handle_final(
    session: &mut ActiveSession,
    text: String,
    actions: &mut Vec<PostAction>,
) {
    session.touch();
    if text.is_empty() {
        return;
    }
    if session.state() == VoiceState::Interrupted {
        session.pending_final = Some(text);
        return;
    }
    session.publish_final(&text);
    let epoch = session.epoch();
    if session.state() == VoiceState::Listening
        && session.machine.on_final_transcript(epoch, &text).is_ok()
    {
        session.pending_final = None;
        session.publish_state();
        actions.push(PostAction::StartRun(session.turn_request(text)));
    }
}

pub(super) fn handle_playback_finished(
    session: &mut ActiveSession,
    epoch: u64,
    utterance_id: &str,
) {
    if epoch != session.epoch() || session.state() == VoiceState::Interrupted {
        return;
    }
    session.tts_active = false;
    session.touch();
    if session.utterance_id.as_deref() == Some(utterance_id) {
        session.utterance_id = None;
    }
    let transitioned = match session.state() {
        VoiceState::Speaking => session.machine.on_tts_finished(epoch).is_ok(),
        VoiceState::Thinking => session.machine.on_run_ended_without_speech(epoch).is_ok(),
        _ => false,
    };
    if transitioned {
        session.run_id = None;
        session.reset_turn();
        session.publish_state();
    }
}

pub(super) fn handle_barge_in(
    session: &mut ActiveSession,
    epoch: u64,
    actions: &mut Vec<PostAction>,
) {
    if session.machine.on_barge_in(epoch).is_err() {
        return;
    }
    session.tts_active = false;
    session.touch();
    session.publish_state();
    if let Some(run_id) = session.run_id.clone() {
        session.cancel_pending = Some(PendingCancel {
            run_id: run_id.clone(),
            epoch,
            deadline: Instant::now() + CANCEL_TIMEOUT,
        });
        actions.push(PostAction::CancelRun {
            session_id: session.id.clone(),
            run_id,
            epoch,
        });
    } else if let Some(request) = complete_interrupt_locked(session) {
        actions.push(PostAction::StartRun(request));
    }
}

pub(super) fn finish_run_text(session: &mut ActiveSession, run_id: &str) {
    if !session.text_sent {
        if session.state() == VoiceState::Thinking {
            let epoch = session.epoch();
            if session.machine.on_run_ended_without_speech(epoch).is_ok() {
                session.run_id = None;
                session.reset_turn();
                session.publish_state();
            }
        }
        return;
    }
    let epoch = session.epoch();
    let utterance = session
        .utterance_id
        .clone()
        .unwrap_or_else(|| run_id.to_string());
    let _ = session.send(protocol::speak_text(&session.id, epoch, "", true));
    let _ = session.send(protocol::speak_end(&session.id, epoch, &utterance));
}

pub(super) fn complete_interrupt_locked(session: &mut ActiveSession) -> Option<VoiceTurnRequest> {
    let epoch = session.epoch();
    session.cancel_pending = None;
    session.tts_active = false;
    session.run_ended = true;
    let pending = session.pending_final.take();
    if session.machine.on_cancelled(epoch).is_err() {
        return None;
    }
    session.run_id = None;
    session.speak_open = false;
    session.text_sent = false;
    session.partial = None;
    session.utterance_id = None;
    session.publish_state();
    let text = pending?;
    session.publish_final(&text);
    if session.machine.on_final_transcript(epoch, &text).is_ok() {
        session.publish_state();
        return Some(session.turn_request(text));
    }
    None
}

fn cancel_watch(
    weak: Weak<VoiceService>,
    bridge: Arc<dyn VoiceRunHost>,
    session_id: String,
    run_id: String,
    epoch: u64,
) {
    let deadline = Instant::now() + CANCEL_TIMEOUT;
    loop {
        let Some(service) = weak.upgrade() else {
            return;
        };
        let mut inner = lock(&service.inner);
        let Some(session) = inner.session.as_ref() else {
            return;
        };
        if session.id != session_id {
            return;
        }
        let pending_epoch = session
            .cancel_pending
            .as_ref()
            .filter(|pending| pending.run_id == run_id)
            .map(|pending| pending.epoch);
        let Some(latest_epoch) = pending_epoch else {
            return;
        };
        if bridge.run_terminal(&run_id) {
            drop(inner);
            service.complete_cancel(&session_id, latest_epoch);
            return;
        }
        let now = Instant::now();
        let _ = epoch;
        if now >= deadline {
            if let Some(session) = inner.session.as_mut()
                && session.id == session_id
            {
                session.cancel_pending = None;
                session.fail(
                    "voice_cancel_timeout",
                    "the active run did not end after cancellation",
                );
            }
            drop(inner);
            service.changed.notify_all();
            return;
        }
        let (guard, _) = service
            .changed
            .wait_timeout(inner, deadline - now)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        drop(guard);
    }
}
