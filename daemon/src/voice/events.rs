//! In-memory bounded event log for voice session/SSE and model progress.
//! Subscribers use bounded channels and drop-guards so slow or disconnected
//! clients never leak memory or stale entries.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use crate::json::Json;

const HISTORY_LIMIT: usize = 256;
const SUBSCRIBER_QUEUE_LIMIT: usize = 256;

#[derive(Debug, Clone)]
pub struct VoiceEvent {
    pub seq: u64,
    pub name: &'static str,
    pub payload: Json,
}

struct LogInner {
    history: VecDeque<VoiceEvent>,
    subscribers: Vec<(u64, SyncSender<VoiceEvent>)>,
    next_subscriber: u64,
    last_seq: u64,
    closed: bool,
}

pub struct EventLog {
    inner: Mutex<LogInner>,
}

/// Subscription handle that removes its entry from `EventLog` on drop.
pub struct EventSubscription {
    log: Weak<EventLog>,
    id: u64,
    receiver: Receiver<VoiceEvent>,
}

impl EventSubscription {
    pub fn recv_timeout(&self, timeout: Duration) -> Result<VoiceEvent, RecvTimeoutError> {
        self.receiver.recv_timeout(timeout)
    }

    #[cfg(test)]
    pub fn recv(&self) -> Result<VoiceEvent, mpsc::RecvError> {
        self.receiver.recv()
    }
}

impl Drop for EventSubscription {
    fn drop(&mut self) {
        if let Some(log) = self.log.upgrade() {
            let mut guard = lock(&log.inner);
            guard.subscribers.retain(|(id, _)| *id != self.id);
        }
    }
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

    pub fn last_seq(&self) -> u64 {
        lock(&self.inner).last_seq
    }

    pub fn publish(&self, name: &'static str, build: impl FnOnce(u64) -> Json) -> u64 {
        let mut guard = lock(&self.inner);
        if guard.closed {
            return guard.last_seq;
        }
        guard.last_seq += 1;
        let seq = guard.last_seq;
        let event = VoiceEvent {
            seq,
            name,
            payload: build(seq),
        };
        if guard.history.len() == HISTORY_LIMIT {
            guard.history.pop_front();
        }
        guard.history.push_back(event.clone());
        guard.subscribers.retain(|(_, sender)| {
            match sender.try_send(VoiceEvent {
                seq: event.seq,
                name: event.name,
                payload: event.payload.clone(),
            }) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
        seq
    }

    pub fn subscribe(self: &Arc<Self>, after: u64) -> (Vec<VoiceEvent>, EventSubscription) {
        let mut guard = lock(&self.inner);
        let replay: Vec<VoiceEvent> = guard
            .history
            .iter()
            .filter(|event| event.seq > after)
            .cloned()
            .collect();
        let (sender, receiver) = mpsc::sync_channel(SUBSCRIBER_QUEUE_LIMIT);
        let id = if !guard.closed {
            let id = guard.next_subscriber;
            guard.next_subscriber += 1;
            guard.subscribers.push((id, sender));
            id
        } else {
            0
        };
        let sub = EventSubscription {
            log: Arc::downgrade(self),
            id,
            receiver,
        };
        (replay, sub)
    }

    pub fn close(&self) {
        let mut guard = lock(&self.inner);
        guard.closed = true;
        guard.subscribers.clear();
    }

    #[cfg(test)]
    pub fn subscriber_count(&self) -> usize {
        lock(&self.inner).subscribers.len()
    }
}

impl Default for EventLog {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_replays_history_after_cursor_and_streams_new_events() {
        let log = Arc::new(EventLog::new());
        let seq1 = log.publish("voice.state", |seq| Json::from(seq as i64));
        let seq2 = log.publish("voice.partial", |seq| Json::from(seq as i64));
        assert_eq!((seq1, seq2), (1, 2));
        let (replay, receiver) = log.subscribe(1);
        assert_eq!(replay.len(), 1);
        assert_eq!(replay[0].seq, 2);
        log.publish("voice.final", |seq| Json::from(seq as i64));
        let event = receiver.recv().expect("live event");
        assert_eq!(event.seq, 3);
        assert_eq!(event.name, "voice.final");
    }

    #[test]
    fn history_is_bounded_and_close_disconnects_subscribers() {
        let log = Arc::new(EventLog::new());
        for _ in 0..(HISTORY_LIMIT + 25) {
            log.publish("voice.level", |seq| Json::from(seq as i64));
        }
        let (replay, receiver) = log.subscribe(0);
        assert_eq!(replay.len(), HISTORY_LIMIT);
        assert_eq!(replay.first().map(|event| event.seq), Some(26));
        log.close();
        assert!(receiver.recv().is_err());
        let after_close = log.publish("voice.level", |seq| Json::from(seq as i64));
        assert_eq!(after_close, HISTORY_LIMIT as u64 + 25);
        let (replay, receiver) = log.subscribe(0);
        assert_eq!(replay.len(), HISTORY_LIMIT);
        assert!(receiver.recv().is_err());
    }

    #[test]
    fn slow_subscriber_is_bounded_and_drop_unsubscribes_immediately() {
        let log = Arc::new(EventLog::new());
        let (_, sub) = log.subscribe(0);
        assert_eq!(log.subscriber_count(), 1);
        for _ in 0..(SUBSCRIBER_QUEUE_LIMIT + 50) {
            log.publish("voice.level", |seq| Json::from(seq as i64));
        }
        assert_eq!(log.subscriber_count(), 1);
        drop(sub);
        assert_eq!(log.subscriber_count(), 0);
    }
}
