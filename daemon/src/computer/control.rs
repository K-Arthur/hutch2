//! Who controls one assistant's browser: the agent, the person, or neither
//! while paused. Transitions wake waiting tool calls without a browser step
//! running, so a run waiting on a take over is never counted as stalled.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::json::Json;

/// How often a waiting call re-checks that its run is still live.
const WAIT_SLICE: Duration = Duration::from_millis(200);
const MAX_INPUT_BYTES: usize = 4096;
const MAX_COORDINATE: f64 = 100_000.0;
const MAX_KEY_TEXT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    AgentControlled,
    Paused,
    TakeOver,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentControlled => "agent_controlled",
            Self::Paused => "paused",
            Self::TakeOver => "take_over",
        }
    }
}

/// Why a call waiting on the browser stopped waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitStop {
    Closed,
    RunEnded,
}

struct Inner {
    state: State,
    closed: bool,
    lease: Option<String>,
    url: Option<String>,
}

struct Watcher {
    id: u64,
    sender: SyncSender<Json>,
}

pub struct Control {
    bot_id: String,
    inner: Mutex<Inner>,
    changed: Condvar,
    watchers: Mutex<Vec<Watcher>>,
    next_watcher: AtomicU64,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Control {
    pub fn new(bot_id: &str) -> Self {
        Self {
            bot_id: bot_id.to_string(),
            inner: Mutex::new(Inner {
                state: State::AgentControlled,
                closed: false,
                lease: None,
                url: None,
            }),
            changed: Condvar::new(),
            watchers: Mutex::new(Vec::new()),
            next_watcher: AtomicU64::new(1),
        }
    }

    pub fn state(&self) -> State {
        locked(&self.inner).state
    }

    pub fn is_closed(&self) -> bool {
        locked(&self.inner).closed
    }

    pub fn lease(&self) -> Option<String> {
        locked(&self.inner).lease.clone()
    }

    pub fn set_lease(&self, lease: Option<String>) {
        locked(&self.inner).lease = lease;
    }

    pub fn url(&self) -> Option<String> {
        locked(&self.inner).url.clone()
    }

    pub fn set_url(&self, url: Option<String>) {
        locked(&self.inner).url = url;
    }

    /// The session fields every screen reads, without locking the browser.
    pub fn view(&self) -> Json {
        let inner = locked(&self.inner);
        Json::object(vec![
            ("bot_id", Json::string(&self.bot_id)),
            ("run_id", Json::from(inner.lease.clone())),
            ("state", Json::string(inner.state.as_str())),
            ("url", Json::from(inner.url.clone())),
        ])
    }

    /// The same fields as an SSE state event.
    pub fn state_event(&self) -> Json {
        let inner = locked(&self.inner);
        Json::object(vec![
            ("type", Json::string("state")),
            ("bot_id", Json::string(&self.bot_id)),
            ("run_id", Json::from(inner.lease.clone())),
            ("state", Json::string(inner.state.as_str())),
            ("url", Json::from(inner.url.clone())),
        ])
    }

    /// Tells watchers about a lease or address change without changing state.
    pub fn announce(&self) {
        self.publish(self.state_event());
    }

    /// Changes the controller and wakes every waiting call and watcher.
    /// Returns false when the session is already closing.
    pub fn set_state(&self, next: State) -> bool {
        {
            let mut inner = locked(&self.inner);
            if inner.closed {
                return false;
            }
            inner.state = next;
        }
        self.changed.notify_all();
        self.publish(self.state_event());
        true
    }

    /// Ends the session: waiting calls wake with `Closed`, and watchers learn
    /// that there is no browser left before the subscription is dropped.
    pub fn close(&self) {
        let event = {
            let mut inner = locked(&self.inner);
            if inner.closed {
                return;
            }
            inner.closed = true;
            Json::object(vec![
                ("type", Json::string("state")),
                ("bot_id", Json::string(&self.bot_id)),
                ("run_id", Json::from(inner.lease.clone())),
                ("state", Json::string("closed")),
                ("url", Json::from(inner.url.clone())),
            ])
        };
        self.changed.notify_all();
        let watchers = std::mem::take(&mut *locked(&self.watchers));
        for watcher in watchers {
            let _ = watcher.sender.try_send(event.clone());
        }
    }

    /// Waits until the agent controls the browser, or the browser or run ends.
    /// `run_id` names a run to keep alive; `None` waits without checking one.
    pub fn wait_agent(
        &self,
        run_id: Option<&str>,
        live: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<(), WaitStop> {
        loop {
            let mut inner = locked(&self.inner);
            if inner.closed {
                return Err(WaitStop::Closed);
            }
            if inner.state == State::AgentControlled {
                return Ok(());
            }
            if let (Some(live), Some(lease)) = (live, run_id.or(inner.lease.as_deref()))
                && !live(lease)
            {
                return Err(WaitStop::RunEnded);
            }
            inner = self
                .changed
                .wait_timeout(inner, WAIT_SLICE)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }

    pub fn subscribe(&self, sender: SyncSender<Json>) -> u64 {
        let id = self.next_watcher.fetch_add(1, Ordering::SeqCst);
        locked(&self.watchers).push(Watcher { id, sender });
        id
    }

    pub fn unsubscribe(&self, id: u64) {
        locked(&self.watchers).retain(|watcher| watcher.id != id);
    }

    fn publish(&self, event: Json) {
        let mut watchers = locked(&self.watchers);
        watchers.retain(|watcher| match watcher.sender.try_send(event.clone()) {
            Ok(()) | Err(TrySendError::Full(_)) => true,
            Err(TrySendError::Disconnected(_)) => false,
        });
    }
}

fn field<'a>(value: &'a Json, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{key} is required"))
}

fn one_of(value: &Json, key: &str, allowed: &[&str]) -> Result<String, String> {
    let found = field(value, key)?;
    if allowed.contains(&found) {
        Ok(found.to_string())
    } else {
        Err(format!("{key} is not a recognised input event"))
    }
}

fn number(value: &Json, key: &str, low: f64, high: f64) -> Result<f64, String> {
    value
        .get(key)
        .and_then(Json::as_f64)
        .filter(|found| found.is_finite() && (low..=high).contains(found))
        .ok_or_else(|| format!("{key} is out of range"))
}

fn optional_text(value: &Json, key: &str, limit: usize) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) if text.chars().count() <= limit && !text.contains('\0') => {
            Ok(Some(text.clone()))
        }
        Some(_) => Err(format!("{key} must be text of at most {limit} characters")),
    }
}

fn mouse_input(value: &Json) -> Result<Json, String> {
    let event = one_of(
        value,
        "eventType",
        &["mouseMoved", "mousePressed", "mouseReleased", "mouseWheel"],
    )?;
    let x = number(value, "x", -MAX_COORDINATE, MAX_COORDINATE)?;
    let y = number(value, "y", -MAX_COORDINATE, MAX_COORDINATE)?;
    let mut fields = vec![
        ("type", Json::string("input_mouse")),
        ("eventType", Json::string(&event)),
        ("x", Json::from(x)),
        ("y", Json::from(y)),
    ];
    if let Some(button) = optional_text(value, "button", 16)? {
        if !["none", "left", "middle", "right", "back", "forward"].contains(&button.as_str()) {
            return Err("button is not a recognised mouse button".to_string());
        }
        fields.push(("button", Json::string(button)));
    }
    let buttons = number(value, "buttons", 0.0, 31.0).unwrap_or(0.0) as u64;
    fields.push(("buttons", Json::from(buttons)));
    let click = number(value, "clickCount", 0.0, 3.0).unwrap_or(0.0) as u64;
    fields.push(("clickCount", Json::from(click)));
    let modifiers = number(value, "modifiers", 0.0, 15.0).unwrap_or(0.0) as u64;
    fields.push(("modifiers", Json::from(modifiers)));
    if event == "mouseWheel" {
        let dx = number(value, "deltaX", -MAX_COORDINATE, MAX_COORDINATE).unwrap_or(0.0);
        let dy = number(value, "deltaY", -MAX_COORDINATE, MAX_COORDINATE).unwrap_or(0.0);
        fields.push(("deltaX", Json::from(dx)));
        fields.push(("deltaY", Json::from(dy)));
    }
    Ok(Json::object(fields))
}

fn keyboard_input(value: &Json) -> Result<Json, String> {
    let event = one_of(
        value,
        "eventType",
        &["keyDown", "keyUp", "rawKeyDown", "char"],
    )?;
    let mut fields = vec![
        ("type", Json::string("input_keyboard")),
        ("eventType", Json::string(event)),
    ];
    let mut named = false;
    for (key, limit) in [("key", 64), ("code", 64)] {
        if let Some(text) = optional_text(value, key, limit)? {
            if text.chars().any(char::is_control) {
                return Err(format!("{key} must not contain control characters"));
            }
            named = true;
            fields.push((key, Json::string(text)));
        }
    }
    if let Some(text) = optional_text(value, "text", MAX_KEY_TEXT)? {
        named = true;
        fields.push(("text", Json::string(text)));
    }
    if !named {
        return Err("a key event needs key, code or text".to_string());
    }
    let modifiers = number(value, "modifiers", 0.0, 15.0).unwrap_or(0.0) as u64;
    fields.push(("modifiers", Json::from(modifiers)));
    if let Some(vk) = value
        .get("windowsVirtualKeyCode")
        .and_then(Json::as_i64)
        .filter(|code| (0..=65535).contains(code))
    {
        fields.push(("windowsVirtualKeyCode", Json::from(vk)));
    }
    Ok(Json::object(fields))
}

fn insert_text(value: &Json) -> Result<Json, String> {
    let text = value
        .get("text")
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty() && text.chars().count() <= MAX_KEY_TEXT)
        .filter(|text| !text.contains('\0'))
        .ok_or("text must be 1 to 128 characters")?;
    Ok(Json::object(vec![
        ("type", Json::string("input_insert_text")),
        ("text", Json::string(text)),
    ]))
}

/// Accepts only mouse, keyboard and insert-text messages from the person's
/// live view, copied onto a small fixed shape; stream control messages such
/// as `config` and `command` are never forwarded.
pub fn validate_input(value: &Json) -> Result<Json, String> {
    if value.to_string().len() > MAX_INPUT_BYTES {
        return Err("input message is too large".to_string());
    }
    match value.get("type").and_then(Json::as_str) {
        Some("input_mouse") => mouse_input(value),
        Some("input_keyboard") => keyboard_input(value),
        Some("input_insert_text") => insert_text(value),
        Some(other) => Err(format!("{other} is not an allowed browser input")),
        None => Err("input needs a type".to_string()),
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
