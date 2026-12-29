//! Take over, hand back, pause, resume and the person's live view. The
//! person's input is accepted only while they have control, and the agent's
//! waiting calls wake on hand back with the old refs dropped.

use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::control::{Control, State, WaitStop, validate_input};
use super::live::{Live, LiveSubscription};
use super::session::Session;
use super::{Computer, Failure, SOURCE, backend, fail, locked};
use crate::json::Json;

fn no_browser() -> Failure {
    fail(404, "no_browser", "this assistant's browser is not open")
}

impl Computer {
    pub(super) fn control_for(&self, bot_id: &str) -> Option<Arc<Control>> {
        locked(&self.controls).get(bot_id).cloned()
    }

    /// Records the browser opening so the run's events stream opens the live
    /// panel without polling.
    pub(super) fn record_session_start(&self, run_id: &str, bot_id: &str, control: &Control) {
        let raw = Json::object(vec![
            ("bot_id", Json::string(bot_id)),
            ("level", Json::from(0u64)),
            ("state", Json::string(State::AgentControlled.as_str())),
            ("reason", Json::string("start")),
            ("run_id", Json::string(run_id)),
            ("url", Json::from(control.url())),
        ]);
        if let Err(error) =
            self.store
                .append_unmapped(run_id, SOURCE, "computer.session.state", raw)
        {
            eprintln!("hutch computer: cannot record start: {error}");
        }
    }

    /// Waits while the person has control or the browser is paused. This is
    /// not a browser step, so no step or call timeout runs and the browser is
    /// not marked broken.
    pub(super) fn wait_control(
        &self,
        control: &Control,
        run_id: Option<&str>,
    ) -> Result<(), Failure> {
        let live =
            |id: &str| !matches!(self.store.run(id), Ok(Some(detail)) if detail.run.terminal);
        control
            .wait_agent(run_id, Some(&live))
            .map_err(|stop| match stop {
                WaitStop::Closed => fail(409, "browser_stopped", "the browser was stopped"),
                WaitStop::RunEnded => fail(
                    409,
                    "run_ended",
                    "the run ended while the person had control",
                ),
            })
    }

    fn session_and_control(
        &self,
        bot_id: &str,
    ) -> Result<(Arc<Mutex<Session>>, Arc<Control>), Failure> {
        let session = self.existing(bot_id).ok_or_else(no_browser)?;
        let control = self.control_for(bot_id).ok_or_else(no_browser)?;
        if control.is_closed() {
            return Err(no_browser());
        }
        Ok((session, control))
    }

    /// Moves the browser to the person. A step already running finishes first;
    /// every later agent call waits without a browser step.
    pub fn takeover(&self, bot_id: &str) -> Result<Json, Failure> {
        let (session, control) = self.session_and_control(bot_id)?;
        let mut guard = locked(&session);
        if !guard.alive() {
            let lease = guard.lease.clone().unwrap_or_default();
            drop(guard);
            self.end(bot_id, &lease, "the browser backend exited");
            return Err(fail(
                503,
                "browser_unavailable",
                "the browser is no longer open",
            ));
        }
        let from = control.state();
        if from == State::TakeOver {
            return Ok(control.view());
        }
        guard.page.refs.clear();
        guard.page.taken_over = true;
        guard.last_used = Instant::now();
        control.set_url(guard.page.url.clone());
        if !control.set_state(State::TakeOver) {
            return Err(fail(409, "browser_stopped", "the browser was stopped"));
        }
        drop(guard);
        self.record_transition(&control, bot_id, from, State::TakeOver, "takeover", vec![]);
        Ok(control.view())
    }

    /// Returns control to the agent with a fresh address and no old refs. The
    /// agent's next snapshot sees the page as it is now, wrapped as untrusted.
    pub fn handback(&self, bot_id: &str) -> Result<Json, Failure> {
        let (session, control) = self.session_and_control(bot_id)?;
        let mut guard = locked(&session);
        let from = control.state();
        match from {
            State::AgentControlled => return Ok(control.view()),
            State::Paused => {
                return Err(fail(
                    409,
                    "not_taken_over",
                    "the person does not have control of this browser",
                ));
            }
            State::TakeOver => {}
        }
        let old_url = guard.page.url.clone();
        let refreshed = guard.refresh_url();
        guard.page.refs.clear();
        guard.page.taken_over = true;
        guard.last_used = Instant::now();
        if let Err(error) = refreshed {
            let broken = guard.broken;
            let alive = guard.alive();
            let lease = guard.lease.clone().unwrap_or_default();
            drop(guard);
            if broken {
                self.end(bot_id, &lease, "a browser step did not answer in time");
            } else if !alive {
                self.end(bot_id, &lease, "the browser backend exited");
            }
            return Err(fail(502, "browser_action_failed", error));
        }
        let new_url = guard.page.url.clone();
        control.set_url(new_url.clone());
        if !control.set_state(State::AgentControlled) {
            return Err(fail(409, "browser_stopped", "the browser was stopped"));
        }
        drop(guard);
        let extras = vec![
            ("old_url", Json::from(old_url.clone())),
            ("new_url", Json::from(new_url.clone())),
            ("page_changed", Json::from(true)),
            ("url_changed", Json::from(old_url != new_url)),
        ];
        self.record_transition(
            &control,
            bot_id,
            from,
            State::AgentControlled,
            "handback",
            extras,
        );
        self.close_live_if_unwatched(bot_id);
        Ok(control.view())
    }

    pub fn pause(&self, bot_id: &str) -> Result<Json, Failure> {
        let (session, control) = self.session_and_control(bot_id)?;
        let _guard = locked(&session);
        let from = control.state();
        match from {
            State::Paused => return Ok(control.view()),
            State::TakeOver => {
                return Err(fail(
                    409,
                    "person_has_control",
                    "the person has control of this browser; hand it back first",
                ));
            }
            State::AgentControlled => {}
        }
        if !control.set_state(State::Paused) {
            return Err(fail(409, "browser_stopped", "the browser was stopped"));
        }
        self.record_transition(&control, bot_id, from, State::Paused, "pause", vec![]);
        Ok(control.view())
    }

    pub fn resume(&self, bot_id: &str) -> Result<Json, Failure> {
        let (session, control) = self.session_and_control(bot_id)?;
        let _guard = locked(&session);
        let from = control.state();
        match from {
            State::AgentControlled => return Ok(control.view()),
            State::TakeOver => {
                return Err(fail(
                    409,
                    "person_has_control",
                    "the person has control of this browser; hand it back first",
                ));
            }
            State::Paused => {}
        }
        if !control.set_state(State::AgentControlled) {
            return Err(fail(409, "browser_stopped", "the browser was stopped"));
        }
        self.record_transition(
            &control,
            bot_id,
            from,
            State::AgentControlled,
            "resume",
            vec![],
        );
        Ok(control.view())
    }

    /// Forwards one validated mouse, keyboard or text event to the browser
    /// only while the person has control.
    pub fn send_input(&self, bot_id: &str, message: Json) -> Result<Json, Failure> {
        let message =
            validate_input(&message).map_err(|reason| fail(400, "invalid_input", reason))?;
        let control = self.control_for(bot_id).ok_or_else(no_browser)?;
        if control.state() != State::TakeOver {
            return Err(fail(
                409,
                "not_taken_over",
                "take over this browser before controlling it",
            ));
        }
        let live = self.live_for(bot_id)?;
        if let Err(reason) = live.send(&message) {
            self.drop_live(bot_id, &live);
            return Err(fail(502, "live_unavailable", reason));
        }
        Ok(Json::object(vec![("sent", Json::from(true))]))
    }

    /// Subscribes a panel to the browser's live view and controller changes.
    /// The live connection closes when the last viewer leaves, unless the
    /// person is using it.
    pub fn subscribe_live(
        &self,
        bot_id: &str,
        sender: SyncSender<Json>,
    ) -> Result<(Json, LiveSubscription), Failure> {
        let control = self.control_for(bot_id).ok_or_else(no_browser)?;
        let live = self.live_for(bot_id)?;
        let initial = control.state_event();
        let subscription = LiveSubscription::new(control, live, sender);
        Ok((initial, subscription))
    }

    fn live_for(&self, bot_id: &str) -> Result<Arc<Live>, Failure> {
        if self.existing(bot_id).is_none() {
            return Err(no_browser());
        }
        let control = self.control_for(bot_id).ok_or_else(no_browser)?;
        let _starting = locked(&self.live_starting);
        {
            let mut lives = locked(&self.lives);
            if let Some(live) = lives.get(bot_id) {
                if !live.is_closed() {
                    return Ok(Arc::clone(live));
                }
                lives.remove(bot_id);
            }
        }
        let port = self.stream_port(bot_id)?;
        let live =
            Live::start(port, control).map_err(|reason| fail(502, "live_unavailable", reason))?;
        locked(&self.lives).insert(bot_id.to_string(), Arc::clone(&live));
        Ok(live)
    }

    fn stream_port(&self, bot_id: &str) -> Result<u16, Failure> {
        let dir = backend::socket_dir(&self.app_data, bot_id)
            .map_err(|reason| fail(503, "live_unavailable", reason))?;
        let path = dir.join(format!("{bot_id}.stream"));
        let text = std::fs::read_to_string(&path).map_err(|_| {
            fail(
                503,
                "live_unavailable",
                "the browser's live view is not ready yet",
            )
        })?;
        text.trim().parse::<u16>().map_err(|_| {
            fail(
                503,
                "live_unavailable",
                "the browser's live view has no valid port",
            )
        })
    }

    fn drop_live(&self, bot_id: &str, live: &Arc<Live>) {
        let mut lives = locked(&self.lives);
        if lives
            .get(bot_id)
            .is_some_and(|current| Arc::ptr_eq(current, live))
        {
            lives.remove(bot_id);
        }
        live.close();
    }

    /// After hand back no panel may keep a screencast open by itself.
    fn close_live_if_unwatched(&self, bot_id: &str) {
        let live = locked(&self.lives).get(bot_id).cloned();
        if let Some(live) = live
            && live.subscribers() == 0
        {
            self.drop_live(bot_id, &live);
        }
    }

    fn record_transition(
        &self,
        control: &Control,
        bot_id: &str,
        from: State,
        to: State,
        reason: &str,
        extra: Vec<(&str, Json)>,
    ) {
        let mut fields = vec![
            ("bot_id", Json::string(bot_id)),
            ("level", Json::from(0u64)),
            ("state", Json::string(to.as_str())),
            ("from_state", Json::string(from.as_str())),
            ("reason", Json::string(reason)),
            ("run_id", Json::from(control.lease())),
            ("url", Json::from(control.url())),
        ];
        fields.extend(extra);
        let raw = Json::object(fields);
        if let Some(run_id) = control.lease().filter(|id| !id.is_empty())
            && let Err(error) =
                self.store
                    .append_unmapped(&run_id, SOURCE, "computer.session.state", raw)
        {
            eprintln!("hutch computer: cannot record {reason}: {error}");
        }
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
