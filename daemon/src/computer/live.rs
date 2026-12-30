//! One assistant's live view: the daemon's client for agent-browser's
//! loopback screencast stream. Frames go only to open panels; nothing is
//! written to disk or sent to the model.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use super::control::{Control, State};
use super::ws::{self, Incoming, Reader, Writer};
use crate::json::Json;

const MAX_FPS: u64 = 4;

struct Subscriber {
    id: u64,
    sender: SyncSender<Json>,
}

pub struct Live {
    writer: Mutex<Writer>,
    subscribers: Mutex<Vec<Subscriber>>,
    next_id: AtomicU64,
    closed: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Live {
    pub fn start(port: u16, control: Arc<Control>) -> Result<Arc<Self>, String> {
        let (reader, writer) = ws::connect(port)?;
        let live = Arc::new(Self {
            writer: Mutex::new(writer),
            subscribers: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
        });
        let config = Json::object(vec![
            ("type", Json::string("config")),
            ("maxFps", Json::from(MAX_FPS)),
        ]);
        if let Err(error) = live.send(&config) {
            live.close();
            return Err(error);
        }
        let weak = Arc::downgrade(&live);
        std::thread::Builder::new()
            .name("hutch-computer-live".into())
            .spawn(move || read_loop(reader, weak, control))
            .map_err(|error| format!("cannot watch the live view: {error}"))?;
        Ok(live)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn subscribe(&self, sender: SyncSender<Json>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        locked(&self.subscribers).push(Subscriber { id, sender });
        id
    }

    pub fn unsubscribe(&self, id: u64) -> usize {
        let mut subscribers = locked(&self.subscribers);
        subscribers.retain(|subscriber| subscriber.id != id);
        subscribers.len()
    }

    pub fn subscribers(&self) -> usize {
        locked(&self.subscribers).len()
    }

    pub fn send(&self, value: &Json) -> Result<(), String> {
        let text = value.to_string();
        locked(&self.writer).send_text(&text)
    }

    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        locked(&self.writer).close();
    }

    fn broadcast(&self, value: Json) {
        let mut subscribers = locked(&self.subscribers);
        subscribers.retain(
            |subscriber| match subscriber.sender.try_send(value.clone()) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            },
        );
    }
}

fn read_loop(mut reader: Reader, weak: Weak<Live>, control: Arc<Control>) {
    let reason = loop {
        match reader.read() {
            Ok(Incoming::Text(text)) => {
                let Ok(value) = crate::json::parse(&text) else {
                    continue;
                };
                let kind = value.get("type").and_then(Json::as_str).unwrap_or("");
                if !matches!(kind, "frame" | "status" | "url" | "tabs") {
                    continue;
                }
                if let Some(url) = value.get("url").and_then(Json::as_str) {
                    control.set_url(Some(url.to_string()));
                }
                let Some(live) = weak.upgrade() else {
                    return;
                };
                live.broadcast(value);
            }
            Ok(Incoming::Ping(payload)) => {
                if let Some(live) = weak.upgrade() {
                    let _ = locked(&live.writer).send_pong(&payload);
                }
            }
            Ok(Incoming::Pong) => {}
            Ok(Incoming::Closed) => break "the live view closed".to_string(),
            Err(error) => break error,
        }
    };
    if let Some(live) = weak.upgrade()
        && !live.closed.swap(true, Ordering::SeqCst)
        && !control.is_closed()
    {
        live.broadcast(Json::object(vec![
            ("type", Json::string("error")),
            ("message", Json::string(reason)),
        ]));
    }
}

/// Keeps a live view subscribed until the panel closes. The browser helper's
/// screencast stops when the last viewer leaves, unless the person has control.
pub struct LiveSubscription {
    control: Arc<Control>,
    live: Arc<Live>,
    control_id: u64,
    live_id: u64,
}

impl LiveSubscription {
    pub fn new(control: Arc<Control>, live: Arc<Live>, sender: SyncSender<Json>) -> Self {
        let control_id = control.subscribe(sender.clone());
        let live_id = live.subscribe(sender);
        Self {
            control,
            live,
            control_id,
            live_id,
        }
    }
}

impl Drop for LiveSubscription {
    fn drop(&mut self) {
        self.control.unsubscribe(self.control_id);
        let remaining = self.live.unsubscribe(self.live_id);
        if self.control.is_closed() || (remaining == 0 && self.control.state() != State::TakeOver) {
            self.live.close();
        }
    }
}
