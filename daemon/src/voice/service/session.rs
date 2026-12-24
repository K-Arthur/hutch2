//! Session control: start/wait, stop, interrupt, mute, mode and push-to-talk.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::host::HostProcess;
use super::super::protocol;
use super::super::session::{ActiveSession, CANCEL_TIMEOUT, PendingCancel};
use super::super::state::{VoiceErrorInfo, VoiceState};
use super::preflight::{preflight_models, start_timeout, validate_request};
use super::{lock, not_found, synthetic_env};
use crate::json::Json;
use crate::voice::{RouteError, StartVoiceRequest, VoiceService};

impl VoiceService {
    pub fn start_session(
        self: &Arc<Self>,
        mut request: StartVoiceRequest,
        idempotency_key: Option<String>,
    ) -> Result<Json, RouteError> {
        let session_mode = validate_request(&request)?;
        if let Some(key) = &idempotency_key {
            let inner = lock(&self.inner);
            if let Some(session) = &inner.session
                && inner.idempotency.get(key) == Some(&session.id)
            {
                return Ok(session.snapshot());
            }
        }
        let binary = super::super::host::resolve_binary(&self.app_data).ok_or_else(|| {
            (
                503,
                "voice_engine_missing".to_string(),
                "the hutch-voice host binary was not found".to_string(),
            )
        })?;
        let synthetic = synthetic_env();
        if !synthetic {
            preflight_models(&self.app_data, &request)?;
        }
        let selection = self.current_selection();
        if request.device_in.is_none() {
            request.device_in = selection.input;
        }
        if request.device_out.is_none() {
            request.device_out = selection.output;
        }
        let (id, epoch) = self.insert_session(&session_mode, &request, idempotency_key)?;
        let host = match self.spawn_host_for(&id, &binary) {
            Ok(host) => host,
            Err(error) => {
                self.remove_session(&id);
                return Err(error);
            }
        };
        if let Err(error) = self.send_start(&id, epoch, &session_mode, &request, synthetic, host) {
            self.remove_session(&id);
            return Err(error);
        }
        let snapshot = self.wait_started(&id, start_timeout())?;
        super::idle::spawn_idle_reaper(self, id);
        Ok(snapshot)
    }

    fn take_errored_session(&self) -> Result<Option<ActiveSession>, RouteError> {
        let mut inner = lock(&self.inner);
        if inner.shutting_down {
            return Err((
                503,
                "voice_unavailable".to_string(),
                "the daemon is shutting down".to_string(),
            ));
        }
        match inner.session.as_ref() {
            Some(existing) if existing.state() == VoiceState::Error => Ok(inner.session.take()),
            Some(existing) => Err((
                409,
                "voice_session_active".to_string(),
                format!("voice session {} is already active", existing.id),
            )),
            None => Ok(None),
        }
    }

    pub(super) fn insert_session(
        &self,
        session_mode: &str,
        request: &StartVoiceRequest,
        idempotency_key: Option<String>,
    ) -> Result<(String, u64), RouteError> {
        if let Some(existing) = self.take_errored_session()? {
            self.finish_session(existing, false);
        }
        let mut inner = lock(&self.inner);
        if inner.shutting_down {
            return Err((
                503,
                "voice_unavailable".to_string(),
                "the daemon is shutting down".to_string(),
            ));
        }
        if let Some(session) = &inner.session {
            return Err((
                409,
                "voice_session_active".to_string(),
                format!("voice session {} is already active", session.id),
            ));
        }
        let id = format!(
            "voice-{}",
            self.next_session
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1
        );
        let events = Arc::new(super::super::events::EventLog::new());
        let session = ActiveSession::new(id.clone(), session_mode.to_string(), request, events);
        session.publish_state();
        let epoch = session.epoch();
        inner.session = Some(session);
        if let Some(key) = idempotency_key {
            inner.idempotency.insert(key, id.clone());
        }
        Ok((id, epoch))
    }

    fn spawn_host_for(
        self: &Arc<Self>,
        id: &str,
        binary: &std::path::Path,
    ) -> Result<HostProcess, RouteError> {
        let weak = Arc::downgrade(self);
        let session_id = id.to_string();
        let on_line = {
            let weak = weak.clone();
            let sid = session_id.clone();
            Arc::new(move |line: String| {
                if let Some(service) = weak.upgrade() {
                    service.handle_host_line(&sid, &line);
                }
            }) as Arc<dyn Fn(String) + Send + Sync>
        };
        let on_closed = {
            let weak = weak.clone();
            Arc::new(move || {
                if let Some(service) = weak.upgrade() {
                    service.handle_host_closed(&session_id);
                }
            }) as Arc<dyn Fn() + Send + Sync>
        };
        HostProcess::spawn(binary, &self.app_data, on_line, on_closed)
            .map_err(|message| (503, "voice_host_spawn_failed".to_string(), message))
    }

    fn send_start(
        &self,
        id: &str,
        epoch: u64,
        session_mode: &str,
        request: &StartVoiceRequest,
        synthetic: bool,
        host: HostProcess,
    ) -> Result<(), RouteError> {
        let mut inner = lock(&self.inner);
        let Some(session) = inner.session.as_mut() else {
            drop(inner);
            host.stop();
            return Err(not_found(id));
        };
        session.host = Some(host);
        let command = protocol::StartCommand {
            mode: session_mode.to_string(),
            voice: request.voice.clone(),
            asr_model: request.asr_model.clone(),
            tts_model: request.tts_model.clone(),
            device_in: request.device_in.clone(),
            device_out: request.device_out.clone(),
            synthetic,
            barge_in: request.barge_in,
        };
        let line = protocol::start_session(id, epoch, &command);
        if let Err(error) = session.send(line) {
            let session = inner.session.take().expect("session exists");
            drop(inner);
            self.finish_session(session, false);
            return Err((503, "voice_host_io".to_string(), error));
        }
        Ok(())
    }

    fn wait_started(&self, id: &str, timeout: Duration) -> Result<Json, RouteError> {
        let deadline = Instant::now() + timeout;
        let mut inner = lock(&self.inner);
        loop {
            let Some(session) = inner.session.as_ref() else {
                return Err((
                    503,
                    "voice_start_failed".to_string(),
                    "the voice session closed while starting".to_string(),
                ));
            };
            if session.id != id {
                return Err(not_found(id));
            }
            if session.started {
                let snapshot = session.snapshot();
                inner.engine_running = true;
                return Ok(snapshot);
            }
            if session.state() == VoiceState::Error {
                let error = session.machine.error().cloned().unwrap_or(VoiceErrorInfo {
                    code: "voice_start_failed".to_string(),
                    message: "the voice host reported an error".to_string(),
                });
                drop(inner);
                let _ = self.stop_session(id);
                return Err((503, error.code, error.message));
            }
            let now = Instant::now();
            if now >= deadline {
                drop(inner);
                let _ = self.stop_session(id);
                return Err((
                    503,
                    "voice_start_timeout".to_string(),
                    "the voice host did not become ready in time".to_string(),
                ));
            }
            let (guard, _) = self
                .changed
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = guard;
        }
    }

    pub fn stop_session(&self, id: &str) -> Result<Json, RouteError> {
        let session = match self.remove_session(id) {
            Some(session) => session,
            None => return Err(not_found(id)),
        };
        self.finish_session(session, true);
        Ok(Json::object(vec![
            ("stopped", Json::from(true)),
            ("session_id", Json::string(id)),
        ]))
    }

    pub(super) fn remove_session(&self, id: &str) -> Option<ActiveSession> {
        let mut inner = lock(&self.inner);
        match &inner.session {
            Some(session) if session.id == id => inner.session.take(),
            _ => None,
        }
    }

    pub(super) fn finish_session(&self, mut session: ActiveSession, cancel_run: bool) {
        if cancel_run
            && let Some(run_id) = &session.run_id
            && let Some(bridge) = self.run_host()
        {
            let _ = bridge.cancel_voice_run(run_id);
        }
        if let Some(host) = &session.host {
            let _ = host.send(&protocol::stop_session(&session.id, session.epoch()));
        }
        session.machine.on_stop();
        let _ = session.publish_state();
        session.events.close();
        if let Some(host) = session.host.take() {
            host.stop();
        }
        let mut inner = lock(&self.inner);
        inner.engine_running = false;
        inner.idempotency.retain(|_, id| id != &session.id);
        drop(inner);
        self.changed.notify_all();
    }

    pub fn interrupt(self: &Arc<Self>, id: &str) -> Result<Json, RouteError> {
        let (cancel, epoch, snapshot) = {
            let mut inner = lock(&self.inner);
            let Some(session) = inner.session.as_mut() else {
                return Err(not_found(id));
            };
            if session.id != id {
                return Err(not_found(id));
            }
            let new_epoch = session.epoch() + 1;
            if session.machine.on_interrupt(new_epoch).is_err() {
                return Err((
                    409,
                    "voice_interrupt_unavailable".to_string(),
                    "the voice session is not running".to_string(),
                ));
            }
            let _ = session.send(protocol::interrupt(id, new_epoch));
            session.tts_active = false;
            session.pending_final = None;
            session.touch();
            let mut cancel = None;
            if session.state() == VoiceState::Interrupted {
                if let Some(run_id) = session.run_id.clone() {
                    let same_pending = session
                        .cancel_pending
                        .as_mut()
                        .filter(|pending| pending.run_id == run_id);
                    if let Some(pending) = same_pending {
                        pending.epoch = new_epoch;
                        pending.deadline = Instant::now() + CANCEL_TIMEOUT;
                    } else {
                        session.cancel_pending = Some(PendingCancel {
                            run_id: run_id.clone(),
                            epoch: new_epoch,
                            deadline: Instant::now() + CANCEL_TIMEOUT,
                        });
                        cancel = Some(run_id);
                    }
                } else {
                    let _ = session.machine.on_cancelled(new_epoch);
                }
            }
            session.publish_state();
            (cancel, new_epoch, session.snapshot())
        };
        self.changed.notify_all();
        if let Some(run_id) = cancel {
            self.drive_cancel(id, &run_id, epoch);
        }
        Ok(snapshot)
    }

    pub fn set_muted(&self, id: &str, muted: bool) -> Result<Json, RouteError> {
        let mut inner = lock(&self.inner);
        let Some(session) = inner.session.as_mut() else {
            return Err(not_found(id));
        };
        if session.id != id {
            return Err(not_found(id));
        }
        session.muted = muted;
        session.touch();
        let line = protocol::set_muted(id, session.epoch(), muted);
        if let Err(error) = session.send(line) {
            session.fail("voice_host_io", &error);
            return Err((503, "voice_host_io".to_string(), error));
        }
        session.publish_state();
        Ok(session.snapshot())
    }

    pub fn set_mode(&self, id: &str, mode: &str) -> Result<Json, RouteError> {
        if !matches!(mode, "hands_free" | "push_to_talk") {
            return Err((
                400,
                "voice_session_mode_invalid".to_string(),
                "mode must be hands_free or push_to_talk".to_string(),
            ));
        }
        let mut inner = lock(&self.inner);
        let Some(session) = inner.session.as_mut() else {
            return Err(not_found(id));
        };
        if session.id != id {
            return Err(not_found(id));
        }
        session.session_mode = mode.to_string();
        session.touch();
        let line = protocol::set_mode(id, session.epoch(), mode);
        if let Err(error) = session.send(line) {
            session.fail("voice_host_io", &error);
            return Err((503, "voice_host_io".to_string(), error));
        }
        session.publish_state();
        Ok(session.snapshot())
    }

    pub fn push_to_talk(&self, id: &str, held: bool) -> Result<Json, RouteError> {
        let mut inner = lock(&self.inner);
        let Some(session) = inner.session.as_mut() else {
            return Err(not_found(id));
        };
        if session.id != id {
            return Err(not_found(id));
        }
        session.touch();
        let line = protocol::push_to_talk(id, session.epoch(), held);
        if let Err(error) = session.send(line) {
            session.fail("voice_host_io", &error);
            return Err((503, "voice_host_io".to_string(), error));
        }
        Ok(session.snapshot())
    }
}
