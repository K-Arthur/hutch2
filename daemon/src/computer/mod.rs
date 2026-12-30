//! Browser use at isolation level 0: each assistant drives a Chrome with a
//! Hutch-owned profile through the agent bridge. Every action is classified
//! here from the page Hutch saw, judged by PolicyGate with that class and
//! target, and only then passed to agent-browser; policy is decided elsewhere.

mod approval;
pub mod backend;
pub mod catalog;
mod chrome_check;
pub mod classify;
mod classify_actions;
mod classify_parse;
mod control;
mod execute;
mod live;
mod mcp_client;
pub mod observe;
pub mod page;
pub mod preview;
mod proxy;
mod proxy_policy;
mod reap;
pub mod screen;
pub mod screenshots;
mod scripts;
#[cfg(test)]
#[path = "security_tests.rs"]
mod security_tests;
mod session;
mod status;
mod takeover;
mod ws;

pub use live::LiveSubscription;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use crate::json::Json;
use crate::store::Store;

use chrome_check::ChromeCheck;
use classify::Classified;
use control::{Control, State as ControlState};
use live::Live;
use page::Page;
use session::Session;

const SOURCE: &str = "hutch:computer";

type Failure = (u16, String, String);

fn fail(status: u16, code: &str, message: impl Into<String>) -> Failure {
    (status, code.to_string(), message.into())
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Computer {
    app_data: PathBuf,
    store: Arc<Store>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    /// The controller of each open browser, readable without its step lock.
    controls: Mutex<HashMap<String, Arc<Control>>>,
    /// Each open browser's live view, created only while watched or taken over.
    lives: Mutex<HashMap<String, Arc<Live>>>,
    live_starting: Mutex<()>,
    /// Assistants whose stopped session is still finishing a step.
    closing: Arc<Mutex<HashSet<String>>>,
    /// Chrome's full SHA-256 passed in this daemon for this path.
    chrome_check: Arc<ChromeCheck>,
    /// Held while a browser starts so one profile never gets two browsers.
    starting: Mutex<()>,
}

fn text_arg<'a>(arguments: &'a Json, key: &str) -> Result<&'a str, String> {
    arguments
        .get(key)
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

impl Computer {
    pub fn new(app_data: PathBuf, store: Arc<Store>) -> Self {
        screenshots::sweep(&app_data);
        let chrome_check = ChromeCheck::begin(&app_data);
        Self {
            app_data,
            store,
            sessions: Mutex::new(HashMap::new()),
            controls: Mutex::new(HashMap::new()),
            lives: Mutex::new(HashMap::new()),
            live_starting: Mutex::new(()),
            closing: Arc::new(Mutex::new(HashSet::new())),
            chrome_check,
            starting: Mutex::new(()),
        }
    }

    /// The backend, checked; Chrome's full hash runs in the background once.
    fn backend(&self) -> Result<backend::Backend, Failure> {
        let unavailable = |message: String| fail(503, "browser_unavailable", message);
        let installed = backend::load(&self.app_data).map_err(unavailable)?;
        self.chrome_check.require(&installed).map_err(unavailable)?;
        Ok(installed)
    }

    /// What the call would do, from the page this assistant's browser shows
    /// now. Called before the gate; an `Err` means the call is refused
    /// without reaching the gate or the browser.
    pub fn classify(
        &self,
        bot_id: &str,
        tool: &str,
        arguments: &Json,
        workspace: &Path,
    ) -> Result<Classified, String> {
        let page = match self.existing(bot_id) {
            None => Page::default(),
            Some(session) => loop {
                let control = self
                    .control_for(bot_id)
                    .unwrap_or_else(|| Arc::clone(&locked(&session).control));
                self.wait_control(&control, None)
                    .map_err(|failure| failure.2)?;
                let guard = locked(&session);
                if guard.control.state() == ControlState::AgentControlled {
                    break guard.page.clone();
                }
            },
        };
        let context = classify::CallContext {
            workspace,
            app_data: &self.app_data,
            bot_id,
        };
        classify::call(&page, tool, arguments, &context)
    }

    /// Checks, after an approval, that the page still shows the action the
    /// person approved. Element actions read the page again first; anything
    /// that changed refuses the call and forgets the old refs.
    pub fn revalidate(
        &self,
        bot_id: &str,
        tool: &str,
        arguments: &Json,
        expected: &Classified,
        workspace: &Path,
    ) -> Result<(), String> {
        self.refresh_before_revalidate(bot_id, tool, arguments)?;
        let now = self.classify(bot_id, tool, arguments, workspace)?;
        if let Err(reason) = classify_actions::ensure_same(expected, &now) {
            if let Some(session) = self.existing(bot_id) {
                locked(&session).page.refs.clear();
            }
            return Err(reason);
        }
        Ok(())
    }

    fn refresh_before_revalidate(
        &self,
        bot_id: &str,
        tool: &str,
        arguments: &Json,
    ) -> Result<(), String> {
        let Some(session) = self.existing(bot_id) else {
            return Ok(());
        };
        loop {
            let control = self
                .control_for(bot_id)
                .unwrap_or_else(|| Arc::clone(&locked(&session).control));
            self.wait_control(&control, None)
                .map_err(|failure| failure.2)?;
            let mut guard = locked(&session);
            if guard.control.state() != ControlState::AgentControlled {
                drop(guard);
                continue;
            }
            if guard.page.taken_over && tool != catalog::SNAPSHOT {
                return Err("the person had control of this browser, so the page may have changed; take computer_snapshot again".to_string());
            }
            if guard.page.url.is_none() {
                return Ok(());
            }
            let fresh = if classify_actions::needs_fresh_snapshot(tool, arguments) {
                guard.snapshot().map(|_| ())
            } else {
                guard.refresh_url().map(|_| ())
            };
            if let Err(error) = fresh {
                let broken = guard.broken;
                let alive = guard.alive();
                drop(guard);
                if broken {
                    self.end(bot_id, "", "a browser step did not answer in time");
                } else if !alive {
                    self.end(bot_id, "", "the browser backend exited");
                }
                return Err(error);
            }
            return Ok(());
        }
    }

    fn existing(&self, bot_id: &str) -> Option<Arc<Mutex<Session>>> {
        locked(&self.sessions).get(bot_id).cloned()
    }

    /// Runs one allowed call for `run_id` on its assistant's browser.
    pub fn call(
        &self,
        run_id: &str,
        bot_id: &str,
        tool: &str,
        arguments: &Json,
        workspace: &Path,
    ) -> Result<Json, Failure> {
        self.reap_idle();
        let session = self.session_for(run_id, bot_id)?;
        loop {
            let control = self
                .control_for(bot_id)
                .unwrap_or_else(|| Arc::clone(&locked(&session).control));
            self.wait_control(&control, Some(run_id))?;
            let mut guard = locked(&session);
            if guard.control.state() != ControlState::AgentControlled {
                drop(guard);
                continue;
            }
            if guard.page.taken_over && tool != catalog::SNAPSHOT {
                return Err(fail(
                    409,
                    "browser_paused",
                    "the person had control of this browser, so the page may have changed; take computer_snapshot again",
                ));
            }
            let context = execute::ExecContext {
                app_data: &self.app_data,
                bot_id,
                workspace,
            };
            let result = execute::act(&mut guard, tool, arguments, &context);
            // A stalled step or an exited backend ends the browser; dropping
            // the session closes it and stops whatever is left of it.
            let why = if guard.broken {
                Some("a browser step did not answer in time")
            } else if !guard.alive() {
                Some("the browser backend exited")
            } else {
                None
            };
            drop(guard);
            if let Some(why) = why {
                self.end(bot_id, run_id, why);
            }
            return result.map_err(|message| fail(502, "browser_action_failed", message));
        }
    }

    fn session_for(&self, run_id: &str, bot_id: &str) -> Result<Arc<Mutex<Session>>, Failure> {
        if let Some(session) = self.leased(run_id, bot_id)? {
            return Ok(session);
        }
        let _starting = locked(&self.starting);
        if locked(&self.closing).contains(bot_id) {
            return Err(fail(
                409,
                "browser_busy",
                "this assistant's browser is still stopping; try again",
            ));
        }
        if let Some(session) = self.leased(run_id, bot_id)? {
            return Ok(session);
        }
        let backend = self.backend()?;
        let control = Arc::new(Control::new(bot_id));
        control.set_lease(Some(run_id.to_string()));
        let mut started = Session::start(
            &self.app_data,
            &backend,
            bot_id,
            Arc::clone(&self.closing),
            Arc::clone(&control),
        )
        .map_err(|message| fail(503, "browser_unavailable", message))?;
        started.lease = Some(run_id.to_string());
        self.record(run_id, "computer session started", bot_id, None);
        self.record_session_start(run_id, bot_id, &control);
        let session = Arc::new(Mutex::new(started));
        locked(&self.controls).insert(bot_id.to_string(), control);
        locked(&self.sessions).insert(bot_id.to_string(), Arc::clone(&session));
        Ok(session)
    }

    /// The assistant's running browser, leased to `run_id`; `None` when there
    /// is none (or it had exited); busy when another live run holds it.
    fn leased(&self, run_id: &str, bot_id: &str) -> Result<Option<Arc<Mutex<Session>>>, Failure> {
        let Some(session) = self.existing(bot_id) else {
            return Ok(None);
        };
        let mut guard = locked(&session);
        if let Some(holder) = guard.lease.clone()
            && holder != run_id
            && self.run_is_live(&holder)
        {
            return Err(fail(
                409,
                "browser_busy",
                format!("this assistant's browser is in use by run {holder}"),
            ));
        }
        if guard.alive() {
            guard.lease = Some(run_id.to_string());
            guard.control.set_lease(Some(run_id.to_string()));
            guard.control.announce();
            drop(guard);
            return Ok(Some(session));
        }
        drop(guard);
        self.end(bot_id, run_id, "the browser backend had exited");
        Ok(None)
    }

    fn run_is_live(&self, run_id: &str) -> bool {
        matches!(self.store.run(run_id), Ok(Some(detail)) if !detail.run.terminal)
    }

    /// Closes agent-controlled sessions idle past `session::IDLE`; their
    /// profiles stay. A browser the person paused or has control of is never
    /// reaped from under them.
    fn reap_idle(&self) {
        let idle: Vec<(String, Option<String>)> = locked(&self.sessions)
            .iter()
            .filter_map(|(bot, session)| {
                let guard = session.try_lock().ok()?;
                if guard.control.state() != ControlState::AgentControlled {
                    return None;
                }
                (Instant::now().duration_since(guard.last_used) > session::IDLE)
                    .then(|| (bot.clone(), guard.lease.clone()))
            })
            .collect();
        for (bot, lease) in idle {
            self.end(&bot, lease.as_deref().unwrap_or(""), "idle");
        }
    }

    fn end(&self, bot_id: &str, run_id: &str, why: &str) {
        let removed = locked(&self.sessions).remove(bot_id);
        let control = locked(&self.controls).remove(bot_id);
        let live = locked(&self.lives).remove(bot_id);
        if removed.is_some() {
            locked(&self.closing).insert(bot_id.to_string());
        }
        if let Some(control) = control {
            control.close();
        }
        if let Some(live) = live {
            live.close();
        }
        if removed.is_some() && !run_id.is_empty() {
            self.record(run_id, "computer session closed", bot_id, Some(why));
        }
    }

    fn record(&self, run_id: &str, reason: &str, bot_id: &str, why: Option<&str>) {
        let raw = Json::object(vec![
            ("bot_id", Json::string(bot_id)),
            ("level", Json::from(0u64)),
            ("why", Json::from(why.map(str::to_string))),
        ]);
        if let Err(error) = self.store.append_unmapped(run_id, SOURCE, reason, raw) {
            eprintln!("hutch computer: cannot record {reason}: {error}");
        }
    }

    /// Closes every browser; called when the daemon stops.
    pub fn shutdown(&self) {
        let sessions = std::mem::take(&mut *locked(&self.sessions));
        let controls = std::mem::take(&mut *locked(&self.controls));
        let lives = std::mem::take(&mut *locked(&self.lives));
        for (_, control) in controls {
            control.close();
        }
        for (_, live) in lives {
            live.close();
        }
        drop(sessions);
    }
}
