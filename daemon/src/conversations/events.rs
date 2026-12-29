//! Live conversation records for `GET /v1/conversations/{id}/events`.
//! Subscribers get every record of their conversation with a `conv_seq`
//! above the one they resumed from; the store listener feeds them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use crate::json::Json;
use crate::store::Store;

use super::{Conversations, lock};

struct Subscriber {
    id: u64,
    conversation_id: String,
    sender: Sender<Json>,
}

#[derive(Default)]
pub struct Hub {
    subscribers: Mutex<Vec<Subscriber>>,
    next_id: AtomicU64,
}

impl Hub {
    pub fn subscribe(&self, conversation_id: &str) -> (u64, Receiver<Json>) {
        let (sender, receiver) = mpsc::channel();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        lock(&self.subscribers).push(Subscriber {
            id,
            conversation_id: conversation_id.to_string(),
            sender,
        });
        (id, receiver)
    }

    pub fn unsubscribe(&self, id: u64) {
        lock(&self.subscribers).retain(|subscriber| subscriber.id != id);
    }

    fn broadcast(&self, record: &Json) {
        let Some(conversation_id) = record
            .get("payload")
            .and_then(|payload| payload.get("conversation_id"))
            .and_then(Json::as_str)
        else {
            return;
        };
        lock(&self.subscribers).retain(|subscriber| {
            subscriber.conversation_id != conversation_id
                || subscriber.sender.send(record.clone()).is_ok()
        });
    }
}

pub(super) fn attach(conversations: &Arc<Conversations>, store: &Store) {
    let weak = Arc::downgrade(conversations);
    store.on_append(Arc::new(move |record| {
        if let Some(conversations) = weak.upgrade() {
            conversations.hub.broadcast(record);
        }
    }));
}

/// A record's `conv_seq`, or 0 when it has none.
pub fn conv_seq(record: &Json) -> u64 {
    record
        .get("payload")
        .and_then(|payload| payload.get("conv_seq"))
        .and_then(Json::as_u64)
        .unwrap_or(0)
}
