//! The turn queue: messages waiting for an agent, and the turn each agent
//! is answering. Pure state with no I/O, so its rules are unit tested.
//!
//! An agent answers one turn at a time across every conversation, because
//! the provider proxy attributes model calls per agent. Turns start in the
//! order their messages arrived; a turn for a busy agent waits without
//! holding back turns for other agents.

use std::collections::{HashMap, HashSet, VecDeque};

use super::TurnExtras;

/// Turns that may wait for one agent in one conversation.
pub const MAX_QUEUED: usize = 20;

#[derive(Clone, Debug)]
pub(crate) struct QueuedTurn {
    pub turn_id: String,
    pub conversation_id: String,
    pub agent_id: String,
    pub message_id: String,
    pub prompt: String,
    pub deadline: Option<String>,
    pub extras: TurnExtras,
    /// 1 for a turn a person's message asked for; each agent-to-agent hop
    /// in a group adds one, up to `group::MAX_ROUNDS`.
    pub round: u32,
    /// The person's message that started this chain of turns.
    pub root_message_id: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveTurn {
    pub turn: QueuedTurn,
    pub run_id: String,
}

#[derive(Default)]
pub(crate) struct Queue {
    waiting: VecDeque<QueuedTurn>,
    /// Turns taken off the queue whose run is being started.
    starting: HashMap<String, QueuedTurn>,
    /// Starting turns whose conversation was cancelled meanwhile.
    cancel_on_start: HashSet<String>,
    active: HashMap<String, ActiveTurn>,
}

impl Queue {
    pub fn waiting_for(&self, conversation_id: &str, agent_id: &str) -> usize {
        self.waiting
            .iter()
            .filter(|turn| turn.conversation_id == conversation_id && turn.agent_id == agent_id)
            .count()
    }

    pub fn push(&mut self, turn: QueuedTurn) {
        self.waiting.push_back(turn);
    }

    /// The oldest waiting turn whose agent is free, taken off the queue.
    /// The caller starts it and either calls `started` or `restore`.
    pub fn next_ready(&mut self, skip: &[String]) -> Option<QueuedTurn> {
        let index = self.waiting.iter().position(|turn| {
            !self.active.contains_key(&turn.agent_id)
                && !self.starting.contains_key(&turn.agent_id)
                && !skip.contains(&turn.turn_id)
        })?;
        let turn = self.waiting.remove(index)?;
        self.starting.insert(turn.agent_id.clone(), turn.clone());
        Some(turn)
    }

    /// Takes one waiting turn to start now, if its agent is free and no
    /// earlier turn waits for the same agent.
    pub fn take(&mut self, turn_id: &str) -> Option<QueuedTurn> {
        let index = self
            .waiting
            .iter()
            .position(|turn| turn.turn_id == turn_id)?;
        let agent = self.waiting[index].agent_id.clone();
        let earlier = self
            .waiting
            .iter()
            .take(index)
            .any(|turn| turn.agent_id == agent);
        if earlier || self.agent_busy(&agent) {
            return None;
        }
        let turn = self.waiting.remove(index)?;
        self.starting.insert(agent, turn.clone());
        Some(turn)
    }

    pub fn agent_busy(&self, agent_id: &str) -> bool {
        self.active.contains_key(agent_id) || self.starting.contains_key(agent_id)
    }

    /// Puts a turn that could not start yet back at its place in line.
    /// Returns false, keeping it out, when its conversation was cancelled.
    pub fn restore(&mut self, turn: QueuedTurn) -> bool {
        self.starting.remove(&turn.agent_id);
        if self.cancel_on_start.remove(&turn.turn_id) {
            return false;
        }
        let position = self
            .waiting
            .iter()
            .position(|waiting| waiting.turn_id > turn.turn_id)
            .unwrap_or(self.waiting.len());
        self.waiting.insert(position, turn);
        true
    }

    /// Records the turn's run. Returns true when its conversation was
    /// cancelled while the run was starting, so the caller cancels the run.
    pub fn started(&mut self, turn: QueuedTurn, run_id: String) -> bool {
        self.starting.remove(&turn.agent_id);
        let cancel = self.cancel_on_start.remove(&turn.turn_id);
        self.active
            .insert(turn.agent_id.clone(), ActiveTurn { turn, run_id });
        cancel
    }

    /// A turn that will not start: it leaves the starting set.
    pub fn abandon(&mut self, turn: &QueuedTurn) {
        self.starting.remove(&turn.agent_id);
        self.cancel_on_start.remove(&turn.turn_id);
    }

    /// Marks the conversation's starting turns for cancel once they start.
    pub fn cancel_starting(&mut self, conversation_id: &str) -> usize {
        let marked: Vec<String> = self
            .starting
            .values()
            .filter(|turn| turn.conversation_id == conversation_id)
            .map(|turn| turn.turn_id.clone())
            .collect();
        let count = marked.len();
        self.cancel_on_start.extend(marked);
        count
    }

    pub fn active(&self) -> Vec<ActiveTurn> {
        self.active.values().cloned().collect()
    }

    pub fn finish(&mut self, run_id: &str) -> Option<ActiveTurn> {
        let agent = self
            .active
            .iter()
            .find(|(_, active)| active.run_id == run_id)
            .map(|(agent, _)| agent.clone())?;
        self.active.remove(&agent)
    }

    /// Removes every waiting turn of a conversation, as on cancel or archive.
    pub fn drain_conversation(&mut self, conversation_id: &str) -> Vec<QueuedTurn> {
        self.drain_where(|turn| turn.conversation_id == conversation_id)
    }

    /// Removes the waiting turns of one agent in one conversation, as when
    /// the agent leaves a group.
    pub fn drain_agent(&mut self, conversation_id: &str, agent_id: &str) -> Vec<QueuedTurn> {
        self.drain_where(|turn| {
            turn.conversation_id == conversation_id && turn.agent_id == agent_id
        })
    }

    fn drain_where(&mut self, matches: impl Fn(&QueuedTurn) -> bool) -> Vec<QueuedTurn> {
        let (dropped, kept): (Vec<_>, Vec<_>) =
            self.waiting.drain(..).partition(|turn| matches(turn));
        self.waiting = kept.into();
        dropped
    }

    pub fn active_in(&self, conversation_id: &str) -> Vec<ActiveTurn> {
        self.active
            .values()
            .filter(|active| active.turn.conversation_id == conversation_id)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, conversation: &str, agent: &str) -> QueuedTurn {
        QueuedTurn {
            turn_id: id.to_string(),
            conversation_id: conversation.to_string(),
            agent_id: agent.to_string(),
            message_id: format!("msg-{id}"),
            prompt: "hi".to_string(),
            deadline: None,
            extras: TurnExtras::default(),
            round: 1,
            root_message_id: format!("msg-{id}"),
        }
    }

    #[test]
    fn a_busy_agent_waits_without_holding_back_other_agents() {
        let mut queue = Queue::default();
        queue.push(turn("turn-1", "conv-a", "mail"));
        queue.push(turn("turn-2", "conv-b", "mail"));
        queue.push(turn("turn-3", "conv-c", "notes"));
        let first = queue.next_ready(&[]).expect("first");
        assert_eq!(first.turn_id, "turn-1");
        assert!(!queue.started(first, "run-1".to_string()));
        let next = queue.next_ready(&[]).expect("other agent");
        assert_eq!(next.turn_id, "turn-3");
        assert_eq!(queue.cancel_starting("conv-c"), 1);
        assert!(
            queue.started(next, "run-3".to_string()),
            "cancelled while starting"
        );
        assert!(queue.next_ready(&[]).is_none(), "mail is busy");
        assert_eq!(
            queue.finish("run-1").map(|a| a.turn.turn_id),
            Some("turn-1".to_string())
        );
        assert_eq!(
            queue.next_ready(&[]).map(|t| t.turn_id),
            Some("turn-2".to_string())
        );
    }

    #[test]
    fn a_turn_that_cannot_start_goes_back_in_order() {
        let mut queue = Queue::default();
        queue.push(turn("turn-1", "conv-a", "mail"));
        queue.push(turn("turn-2", "conv-a", "notes"));
        let blocked = queue.next_ready(&[]).expect("first");
        assert!(queue.restore(blocked));
        let skip = vec!["turn-1".to_string()];
        assert_eq!(
            queue.next_ready(&skip).map(|t| t.turn_id),
            Some("turn-2".to_string())
        );
        assert_eq!(queue.waiting_for("conv-a", "mail"), 1);
    }

    #[test]
    fn draining_a_conversation_keeps_the_others() {
        let mut queue = Queue::default();
        queue.push(turn("turn-1", "conv-a", "mail"));
        queue.push(turn("turn-2", "conv-b", "mail"));
        queue.push(turn("turn-3", "conv-a", "notes"));
        assert_eq!(queue.drain_agent("conv-a", "notes").len(), 1);
        let dropped = queue.drain_conversation("conv-a");
        assert_eq!(dropped.len(), 1);
        assert_eq!(queue.waiting_for("conv-b", "mail"), 1);
    }
}
