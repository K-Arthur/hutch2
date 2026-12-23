use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use crate::json::Json;
use crate::store::Store;

pub(crate) enum HubEvent {
    Record { store_seq: u64, value: Json },
    State(Json),
}

struct Subscriber {
    id: u64,
    run_id: String,
    after: u32,
    sender: Sender<HubEvent>,
}

pub(crate) struct Hub {
    store: Arc<Store>,
    subscribers: Mutex<Vec<Subscriber>>,
    next_id: AtomicU64,
    stop: AtomicBool,
    stop_signal: Mutex<()>,
    stop_changed: Condvar,
}

impl Hub {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            subscribers: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            stop: AtomicBool::new(false),
            stop_signal: Mutex::new(()),
            stop_changed: Condvar::new(),
        }
    }

    pub fn subscribe(&self, run_id: &str, after: u32) -> (u64, Receiver<HubEvent>) {
        let (sender, receiver) = mpsc::channel();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.lock().push(Subscriber {
            id,
            run_id: run_id.to_string(),
            after,
            sender,
        });
        (id, receiver)
    }

    pub fn unsubscribe(&self, id: u64) {
        self.lock().retain(|subscriber| subscriber.id != id);
    }

    pub fn catch_up(&self, run_id: &str, after: u32) -> Result<Vec<Json>, String> {
        let records = self
            .store
            .run_records(run_id)
            .map_err(|error| error.to_string())?;
        Ok(records
            .into_iter()
            .filter(|record| {
                record.get("run_seq").and_then(Json::as_u32).unwrap_or(0) > after
                    && !is_approval(record)
            })
            .collect())
    }

    pub fn state(&self, run_id: &str) -> Json {
        match self.store.run(run_id) {
            Ok(Some(detail)) => Json::object(vec![
                ("run_id", Json::string(run_id)),
                ("state", Json::string(detail.run.state)),
                ("terminal", Json::from(detail.run.terminal)),
                (
                    "pending_approval_id",
                    Json::from(detail.run.pending_approval_id),
                ),
            ]),
            _ => Json::object(vec![
                ("run_id", Json::string(run_id)),
                ("state", Json::string("unreachable")),
                ("terminal", Json::from(false)),
                ("pending_approval_id", Json::Null),
            ]),
        }
    }

    pub fn start(self: &Arc<Self>) -> thread::JoinHandle<()> {
        let weak = Arc::downgrade(self);
        self.store.on_append(Arc::new(move |record| {
            if let Some(hub) = weak.upgrade() {
                hub.broadcast(record);
            }
        }));
        let hub = Arc::clone(self);
        thread::spawn(move || hub.wait_stop())
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        {
            let _guard = self.lock_stop();
            self.stop_changed.notify_all();
        }
    }

    fn wait_stop(&self) {
        let mut guard = self.lock_stop();
        while !self.stop.load(Ordering::SeqCst) {
            guard = match self.stop_changed.wait(guard) {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
    }

    fn lock_stop(&self) -> std::sync::MutexGuard<'_, ()> {
        match self.stop_signal.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn broadcast(&self, record: &Json) {
        if self.stop.load(Ordering::SeqCst) {
            return;
        }
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            return;
        };
        let run_seq = record.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
        let approval = is_approval(record);
        let ended = record.get("type").and_then(Json::as_str) == Some("run.ended");
        let state = if approval || ended {
            Some(self.state(run_id))
        } else {
            None
        };
        let store_seq = record.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
        let mut stale = Vec::new();
        {
            let mut subscribers = self.lock();
            for subscriber in subscribers.iter() {
                if subscriber.run_id != run_id || run_seq <= subscriber.after {
                    continue;
                }
                let outcome = if approval {
                    state
                        .as_ref()
                        .map(|state| subscriber.sender.send(HubEvent::State(state.clone())))
                        .unwrap_or(Ok(()))
                } else {
                    subscriber
                        .sender
                        .send(HubEvent::Record {
                            store_seq,
                            value: record.clone(),
                        })
                        .and_then(|_| {
                            if ended {
                                match state.as_ref() {
                                    Some(state) => {
                                        subscriber.sender.send(HubEvent::State(state.clone()))
                                    }
                                    None => Ok(()),
                                }
                            } else {
                                Ok(())
                            }
                        })
                };
                if outcome.is_err() {
                    stale.push(subscriber.id);
                }
            }
            subscribers.retain(|subscriber| !stale.contains(&subscriber.id));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Subscriber>> {
        match self.subscribers.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

fn is_approval(record: &Json) -> bool {
    matches!(
        record.get("type").and_then(Json::as_str),
        Some("approval.requested")
            | Some("approval.decided")
            | Some("approval.expired")
            | Some("approval.withdrawn")
    )
}
