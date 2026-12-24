//! In-memory bounded event log for media job progress SSE streams.
//! Subscribers are fed on publish; there is no polling loop.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;

const HISTORY_LIMIT: usize = 256;

#[derive(Debug, Clone)]
pub struct MediaEvent {
    pub seq: u64,
    pub name: &'static str,
    pub payload: Json,
}

struct LogInner {
    history: VecDeque<MediaEvent>,
    subscribers: Vec<(u64, Sender<MediaEvent>)>,
    next_subscriber: u64,
    last_seq: u64,
    closed: bool,
}

pub struct EventLog {
    inner: Mutex<LogInner>,
}

impl EventLog {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(LogInner {
                history: VecDeque::new(),
                subscribers: Vec::new(),
                next_subscriber: 1,
                last_seq: 0,
                closed: false,
            }),
        }
    }

    pub fn publish(&self, name: &'static str, build: impl FnOnce(u64) -> Json) -> u64 {
        let mut guard = lock(&self.inner);
        if guard.closed {
            return guard.last_seq;
        }
        guard.last_seq += 1;
        let seq = guard.last_seq;
        let event = MediaEvent {
            seq,
            name,
            payload: build(seq),
        };
        if guard.history.len() == HISTORY_LIMIT {
            guard.history.pop_front();
        }
        guard.history.push_back(event.clone());
        guard.subscribers.retain(|(_, sender)| {
            sender
                .send(MediaEvent {
                    seq: event.seq,
                    name: event.name,
                    payload: event.payload.clone(),
                })
                .is_ok()
        });
        seq
    }

    pub fn subscribe(&self, after: u64) -> (Vec<MediaEvent>, Receiver<MediaEvent>) {
        let mut guard = lock(&self.inner);
        let replay: Vec<MediaEvent> = guard
            .history
            .iter()
            .filter(|event| event.seq > after)
            .cloned()
            .collect();
        let (sender, receiver) = mpsc::channel();
        if !guard.closed {
            let id = guard.next_subscriber;
            guard.next_subscriber += 1;
            guard.subscribers.push((id, sender));
        }
        (replay, receiver)
    }

    pub fn close(&self) {
        let mut guard = lock(&self.inner);
        guard.closed = true;
        guard.subscribers.clear();
    }
}

impl Default for EventLog {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_replays_after_cursor_and_close_disconnects() {
        let log = EventLog::new();
        let first = log.publish("media.job", |seq| Json::from(seq as i64));
        let second = log.publish("media.job", |seq| Json::from(seq as i64));
        assert_eq!((first, second), (1, 2));
        let (replay, receiver) = log.subscribe(1);
        assert_eq!(replay.len(), 1);
        assert_eq!(replay[0].seq, 2);
        log.publish("media.job", |seq| Json::from(seq as i64));
        assert_eq!(receiver.recv().expect("live").seq, 3);
        log.close();
        assert!(receiver.recv().is_err());
        let (replay, receiver) = log.subscribe(0);
        assert_eq!(replay.len(), 3);
        assert!(receiver.recv().is_err());
    }
}
