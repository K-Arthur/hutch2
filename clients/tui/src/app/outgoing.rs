//! Your message on its way: waiting behind a run, or refused by the channel.
//!
//! A message with no run yet has no transcript to read its state from, so these
//! two states are small local facts (`queue`, `failed_send`). They are drawn at
//! the end of the stream and gone the moment a run exists for the message: from
//! then on the transcript is the record. Sending needs no fact of its own, since
//! it is exactly the time between a send and the channel's answer (`sending`).
use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;
use crate::transcript::{Item, ItemKind, Outgoing, SendState};

/// What the channel refused, kept whole so it can be sent again or edited.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FailedSend {
    pub text: String,
    pub reason: String,
}

impl App {
    /// The refused message, then the queued one, as stream items.
    pub(crate) fn outgoing_items(&self) -> Vec<Item> {
        let failed = self.failed_send.iter().map(|failed| {
            (
                failed.text.clone(),
                SendState::Failed(failed.reason.clone()),
            )
        });
        let queued = self
            .queue
            .iter()
            .map(|text| (text.clone(), SendState::Queued));
        failed
            .chain(queued)
            .map(|(text, state)| Item {
                kind: ItemKind::Outgoing(Outgoing { text, state }),
                time: None,
            })
            .collect()
    }

    /// Changes whenever what `outgoing_items` returns does, so the timeline cache
    /// knows to rebuild.
    pub(crate) fn outgoing_fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.failed_send.hash(&mut hasher);
        self.queue.hash(&mut hasher);
        hasher.finish()
    }

    /// The channel refused `text`, as typed (with any `@bot` it began with, so a
    /// retry goes to the same bot). No run exists, so the text is not part of any
    /// transcript: it moves out of the chat prompt and into the failed message.
    pub(super) fn fail_send(&mut self, text: String, reason: String) {
        if self.current_run.is_none() {
            self.chat_prompt.clear();
        }
        self.failed_send = Some(FailedSend { text, reason });
    }

    /// Forget a message that has not become a run, and the answer still awaited
    /// for it: a queued or refused message belongs to the chat it was typed in.
    pub(super) fn clear_outgoing(&mut self) {
        self.queue = None;
        self.failed_send = None;
        self.awaiting_run = None;
    }

    /// Send the refused message again. It is dropped from view by the send itself,
    /// so a channel that is still not connected leaves it where it is.
    pub(crate) fn retry_failed_send(&mut self) {
        if let Some(failed) = self.failed_send.clone() {
            self.dispatch_send(failed.text);
        }
    }

    /// Take the message back into the composer to change it. What is typed there
    /// is never overwritten.
    pub(crate) fn edit_outgoing(&mut self, queued: bool) {
        if !self.composer.is_empty() {
            self.set_notice("clear what you are typing first; the message stays where it is");
            return;
        }
        let Some(text) = self.take_outgoing(queued) else {
            return;
        };
        self.leave_stream();
        self.set_composer(text);
        self.maybe_send_queued();
    }

    /// Drop the message: cancel a queued one, discard a refused one.
    pub(crate) fn discard_outgoing(&mut self, queued: bool) {
        if self.take_outgoing(queued).is_some() {
            self.leave_stream();
            self.set_notice(if queued {
                "queued message cancelled"
            } else {
                "message discarded"
            });
            self.maybe_send_queued();
        }
    }

    fn take_outgoing(&mut self, queued: bool) -> Option<String> {
        if queued {
            self.queue.take()
        } else {
            self.failed_send.take().map(|failed| failed.text)
        }
    }

    fn leave_stream(&mut self) {
        self.focus = Focus::Composer;
        self.stream_focus = None;
        self.work.t6.stream_inner_scroll = 0;
        self.work.t6.stream_new_below = 0;
        self.dirty = true;
    }
}
