//! Browser use at isolation level 0: each assistant drives a Chrome with a
//! Hutch-owned profile through the agent bridge. Every action is classified
//! here from the page Hutch saw, judged by PolicyGate with that class and
//! target, and only then passed to agent-browser. Nothing here decides
//! whether an action may happen.

mod approval;
pub mod backend;
pub mod catalog;
pub mod classify;
mod mcp_client;
pub mod observe;
pub mod page;
pub mod preview;
mod reap;
pub mod screen;
pub mod screenshots;
mod session;
mod status;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use crate::json::Json;
use crate::store::Store;

use classify::Classified;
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
    /// Chrome's full SHA-256 passed in this daemon (the path it passed for).
    chrome_check: Arc<ChromeCheck>,
    /// Held while a browser starts, so two calls never start two browsers on
    /// one profile.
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
            chrome_check,
            starting: Mutex::new(()),
        }
    }

    /// The backend, checked: the quick checks every time, Chrome's full hash
    /// once per daemon (started in the background when the daemon starts).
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
    ) -> Result<Classified, String> {
        let page = self
            .existing(bot_id)
            .map(|session| locked(&session).page.clone())
            .unwrap_or_default();
        match tool {
            catalog::OPEN => classify::open(text_arg(arguments, "url")?),
            catalog::SNAPSHOT => classify::snapshot(&page),
            catalog::CLICK => classify::click(&page, text_arg(arguments, "ref")?),
            catalog::FILL => {
                let text = arguments
                    .get("text")
                    .and_then(Json::as_str)
                    .ok_or("text is required")?;
                classify::fill(&page, text_arg(arguments, "ref")?, text)
            }
            catalog::PRESS => classify::press(&page, text_arg(arguments, "key")?),
            catalog::BACK => classify::back(&page),
            other => Err(format!("unknown browser tool {other}")),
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
    ) -> Result<Json, Failure> {
        self.reap_idle();
        let session = self.session_for(run_id, bot_id)?;
        let mut session = locked(&session);
        let result = act(&mut session, tool, arguments);
        // A stalled step or an exited backend ends the browser; dropping the
        // session closes it and stops whatever is left of it.
        let why = if session.broken {
            Some("a browser step did not answer in time")
        } else if !session.alive() {
            Some("the browser backend exited")
        } else {
            None
        };
        drop(session);
        if let Some(why) = why {
            self.end(bot_id, run_id, why);
        }
        result.map_err(|message| fail(502, "browser_action_failed", message))
    }

    fn session_for(&self, run_id: &str, bot_id: &str) -> Result<Arc<Mutex<Session>>, Failure> {
        if let Some(session) = self.leased(run_id, bot_id)? {
            return Ok(session);
        }
        let _starting = locked(&self.starting);
        if let Some(session) = self.leased(run_id, bot_id)? {
            return Ok(session);
        }
        let backend = self.backend()?;
        let mut started = Session::start(&self.app_data, &backend, bot_id)
            .map_err(|message| fail(503, "browser_unavailable", message))?;
        started.lease = Some(run_id.to_string());
        self.record(run_id, "computer session started", bot_id, None);
        let session = Arc::new(Mutex::new(started));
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

    /// Closes sessions idle past `session::IDLE`; their profiles stay.
    fn reap_idle(&self) {
        let idle: Vec<(String, Option<String>)> = locked(&self.sessions)
            .iter()
            .filter_map(|(bot, session)| {
                let guard = session.try_lock().ok()?;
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
        locked(&self.sessions).clear();
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn act(session: &mut Session, tool: &str, arguments: &Json) -> Result<Json, String> {
    let arg = |key: &str| text_arg(arguments, key).map(str::to_string);
    let selector = |key: &str| arg(key).map(|r| format!("@{}", r.trim().trim_start_matches('@')));
    match tool {
        catalog::OPEN => {
            session.tool(
                "agent_browser_open",
                Json::object(vec![("url", Json::string(arg("url")?))]),
            )?;
            page_answer(session, "opened")
        }
        catalog::SNAPSHOT => {
            let text = session.snapshot()?;
            let url = session.page.url.clone().unwrap_or_default();
            Ok(Json::object(vec![
                ("url", Json::string(&url)),
                ("page", Json::string(observe::untrusted_page(&url, &text))),
            ]))
        }
        catalog::CLICK => {
            session.tool(
                "agent_browser_click",
                Json::object(vec![("selector", Json::string(selector("ref")?))]),
            )?;
            page_answer(session, "clicked")
        }
        catalog::FILL => {
            let text = arguments
                .get("text")
                .and_then(Json::as_str)
                .ok_or("text is required")?;
            let fields = vec![
                ("selector", Json::string(selector("ref")?)),
                ("text", Json::string(text)),
            ];
            session.tool("agent_browser_fill", Json::object(fields))?;
            Ok(Json::object(vec![("done", Json::string("typed"))]))
        }
        catalog::PRESS => {
            session.tool(
                "agent_browser_press",
                Json::object(vec![("key", Json::string(arg("key")?))]),
            )?;
            page_answer(session, "pressed")
        }
        catalog::BACK => {
            session.tool("agent_browser_back", Json::object(vec![]))?;
            page_answer(session, "went back")
        }
        other => Err(format!("unknown browser tool {other}")),
    }
}

/// After anything that can navigate: where the browser is now. The refs of
/// the page before are gone, so the agent snapshots again before it acts.
fn page_answer(session: &mut Session, done: &str) -> Result<Json, String> {
    let url = session.refresh_url()?;
    Ok(Json::object(vec![
        ("done", Json::string(done)),
        ("url", Json::string(url)),
        (
            "next",
            Json::string("take computer_snapshot to see the page"),
        ),
    ]))
}

/// Chrome's full SHA-256, checked once per daemon. Hashing a 300 MB browser
/// takes a moment, so the check starts with the daemon and the first browser
/// call waits for it rather than doing it inside its own time limit.
struct ChromeCheck {
    verified: Mutex<Option<PathBuf>>,
    running: Mutex<bool>,
    done: std::sync::Condvar,
}

impl ChromeCheck {
    fn begin(app_data: &std::path::Path) -> Arc<Self> {
        let check = Arc::new(Self {
            verified: Mutex::new(None),
            running: Mutex::new(false),
            done: std::sync::Condvar::new(),
        });
        if let Ok(installed) = backend::load(app_data) {
            *locked(&check.running) = true;
            let background = Arc::clone(&check);
            let spawned = std::thread::Builder::new()
                .name("hutch-computer-chrome-check".into())
                .spawn(move || background.finish(&installed));
            if spawned.is_err() {
                *locked(&check.running) = false;
            }
        }
        check
    }

    fn finish(&self, installed: &backend::Backend) {
        if backend::verify_chrome(installed).is_ok() {
            *locked(&self.verified) = Some(installed.chrome.clone());
        }
        *locked(&self.running) = false;
        self.done.notify_all();
    }

    /// Waits for a check in flight; checks now when none has passed for
    /// this Chrome. A failed check is not remembered, so it runs again.
    fn require(&self, installed: &backend::Backend) -> Result<(), String> {
        let mut running = locked(&self.running);
        while *running {
            running = self
                .done
                .wait(running)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if locked(&self.verified).as_deref() == Some(installed.chrome.as_path()) {
            return Ok(());
        }
        backend::verify_chrome(installed)?;
        *locked(&self.verified) = Some(installed.chrome.clone());
        Ok(())
    }
}
