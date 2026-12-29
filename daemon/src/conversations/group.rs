//! Group conversations: several agents and the person in one thread.
//!
//! A person's message goes to the agents it mentions, otherwise to the lead
//! (or to nobody when the group answers only mentions; the message is then
//! context the agents see on their next turn). An agent's reply that
//! mentions other agents hands them a turn, for at most `MAX_ROUNDS` rounds
//! per person's message; a reply that mentions nobody settles the round.
//!
//! Every turn in a group carries the person's message that started it as
//! its run's origin, so the intent checker reads that message and never an
//! agent's words.

use crate::json::Json;
use crate::store::{ConversationMeta, EventType};

use super::mentions::{Member, check_rule};
use super::ops::{CreateRequest, text_content};
use super::queue::{MAX_QUEUED, QueuedTurn};
use super::reply::seed_line;
use super::{ConversationError, Conversations, lock};

/// Agents one group may hold, the lead included.
pub const MAX_GROUP_AGENTS: usize = 8;
/// Turns one person's message may lead to, counting the first.
pub const MAX_ROUNDS: u32 = 3;
/// Messages since an agent's last reply that its next turn shows it.
const CONTEXT_MESSAGES: usize = 12;

impl Conversations {
    pub(crate) fn members(&self, meta: &ConversationMeta) -> Vec<Member> {
        meta.agents()
            .into_iter()
            .map(|id| {
                let name = crate::bots::config::load_optional(&self.app_data, &id)
                    .ok()
                    .flatten()
                    .map(|config| config.name)
                    .unwrap_or_else(|| id.clone());
                Member { id, name }
            })
            .collect()
    }

    pub(crate) fn create_group(
        &self,
        request: &CreateRequest,
    ) -> Result<ConversationMeta, ConversationError> {
        let mut roster = vec![request.agent_id.clone()];
        for member in &request.members {
            if !roster.contains(member) {
                roster.push(member.clone());
            }
        }
        if roster.len() < 2 || roster.len() > MAX_GROUP_AGENTS {
            return Err(ConversationError::new(
                400,
                "invalid_roster",
                format!("a group holds 2 to {MAX_GROUP_AGENTS} agents, the lead included"),
            ));
        }
        for agent in &roster {
            self.require_agent(agent)?;
        }
        let rule = request.mention_rule.as_deref().unwrap_or("lead");
        let id = self.created(request, rule)?;
        for member in &roster[1..] {
            self.join(&id, "agent", member, "member")?;
        }
        self.get(&id)
    }

    pub fn add_agent(
        &self,
        id: &str,
        agent_id: &str,
    ) -> Result<ConversationMeta, ConversationError> {
        let meta = self.group(id)?;
        if meta.agents().iter().any(|agent| agent == agent_id) {
            return Ok(meta);
        }
        if meta.agents().len() >= MAX_GROUP_AGENTS {
            return Err(ConversationError::new(
                409,
                "roster_full",
                format!("a group holds at most {MAX_GROUP_AGENTS} agents"),
            ));
        }
        self.require_agent(agent_id)?;
        self.join(id, "agent", agent_id, "member")?;
        self.get(id)
    }

    /// Drops the agent's waiting turns, cancels its running one and records
    /// that it left. The lead cannot leave; make another agent lead first.
    pub fn remove_agent(
        &self,
        id: &str,
        agent_id: &str,
    ) -> Result<ConversationMeta, ConversationError> {
        let meta = self.group(id)?;
        if !meta.agents().iter().any(|agent| agent == agent_id) {
            return Err(not_member(agent_id));
        }
        if meta.lead_agent_id.as_deref() == Some(agent_id) {
            return Err(ConversationError::new(
                409,
                "lead_cannot_leave",
                "make another agent the lead before removing this one",
            ));
        }
        let (dropped, running) = {
            let mut queue = lock(&self.queue);
            let running: Vec<String> = queue
                .active_in(id)
                .into_iter()
                .filter(|active| active.turn.agent_id == agent_id)
                .map(|active| active.run_id)
                .collect();
            (queue.drain_agent(id, agent_id), running)
        };
        for turn in dropped {
            self.end_turn(&turn, None, "dropped", Some("the agent left the group"))?;
        }
        if let Some(runner) = self.runner.get() {
            for run_id in running {
                runner
                    .cancel(&run_id)
                    .map_err(|message| ConversationError::new(502, "backend_error", message))?;
            }
        }
        self.append(
            EventType::ParticipantLeft,
            id,
            vec![
                (
                    "participant",
                    Json::object(vec![
                        ("kind", Json::string("agent")),
                        ("id", Json::string(agent_id)),
                    ]),
                ),
                ("role", Json::string("member")),
            ],
        )?;
        self.get(id)
    }

    pub fn set_lead(
        &self,
        id: &str,
        agent_id: &str,
    ) -> Result<ConversationMeta, ConversationError> {
        let meta = self.group(id)?;
        if !meta.agents().iter().any(|agent| agent == agent_id) {
            return Err(not_member(agent_id));
        }
        self.append(
            EventType::ConversationUpdated,
            id,
            vec![("lead_agent_id", Json::string(agent_id))],
        )?;
        self.get(id)
    }

    pub fn set_mention_rule(
        &self,
        id: &str,
        rule: &str,
    ) -> Result<ConversationMeta, ConversationError> {
        self.group(id)?;
        check_rule(rule)?;
        self.append(
            EventType::ConversationUpdated,
            id,
            vec![("mention_rule", Json::string(rule))],
        )?;
        self.get(id)
    }

    fn group(&self, id: &str) -> Result<ConversationMeta, ConversationError> {
        let meta = self.get(id)?;
        if meta.kind != "group" {
            return Err(ConversationError::new(
                409,
                "not_a_group",
                "only a group conversation changes its agents, lead or mention rule",
            ));
        }
        Ok(meta)
    }

    /// After an agent's reply in a group: the agents it mentions get the
    /// next round, unless the round limit is reached.
    pub(crate) fn follow_up(
        &self,
        turn: &QueuedTurn,
        message_id: &str,
        content: &str,
        mentioned: &[String],
    ) -> Result<(), ConversationError> {
        let next: Vec<&String> = mentioned
            .iter()
            .filter(|agent| **agent != turn.agent_id)
            .collect();
        if next.is_empty() {
            return Ok(());
        }
        let meta = self.get(&turn.conversation_id)?;
        if meta.archived {
            return Ok(());
        }
        if turn.round >= MAX_ROUNDS {
            return self.note(
                &meta.id,
                Some(message_id),
                &format!(
                    "Hutch stopped the hand-offs here: the agents took {MAX_ROUNDS} turns for this message. Mention an agent to carry on."
                ),
            );
        }
        let mut skipped = false;
        for agent in next {
            if lock(&self.queue).waiting_for(&meta.id, agent) >= MAX_QUEUED {
                skipped = true;
                continue;
            }
            self.queue_turn(
                &meta,
                agent,
                message_id,
                super::ops::TurnSpec {
                    prompt: content.to_string(),
                    deadline: None,
                    extras: Default::default(),
                    round: turn.round + 1,
                    root_message_id: turn.root_message_id.clone(),
                },
            )?;
        }
        if skipped {
            self.note(
                &meta.id,
                Some(message_id),
                &format!(
                    "Hutch stopped the hand-offs here: an agent already has {MAX_QUEUED} messages waiting."
                ),
            )?;
        }
        self.wake();
        Ok(())
    }

    /// A message from Hutch itself: never a user turn, so it starts no run and
    /// approves nothing.
    pub(crate) fn note(
        &self,
        id: &str,
        in_reply_to: Option<&str>,
        text: &str,
    ) -> Result<(), ConversationError> {
        let message_id = self.mint("msg");
        self.append(
            EventType::MessagePosted,
            id,
            vec![
                ("message_id", Json::string(&message_id)),
                (
                    "author",
                    Json::object(vec![("kind", Json::string("hutch")), ("id", Json::Null)]),
                ),
                ("content", text_content(text)),
                ("mentions", Json::Array(Vec::new())),
                ("in_reply_to", Json::from(in_reply_to.map(str::to_string))),
                ("run_id", Json::Null),
            ],
        )
        .map(|_| ())
    }

    /// What a group turn sends the agent: who is in the group, what was said
    /// since the agent last spoke, and the message it answers.
    pub(crate) fn group_prompt(
        &self,
        meta: &ConversationMeta,
        turn: &QueuedTurn,
    ) -> Result<String, ConversationError> {
        let members = self.members(meta);
        let me = members
            .iter()
            .find(|member| member.id == turn.agent_id)
            .map(|member| format!("{} (@{})", member.name, member.id))
            .unwrap_or_else(|| format!("@{}", turn.agent_id));
        let others: Vec<String> = members
            .iter()
            .filter(|member| member.id != turn.agent_id)
            .map(|member| format!("{} (@{})", member.name, member.id))
            .collect();
        let (context, trigger) = self.context_since(meta, turn)?;
        let mut prompt = format!(
            "You are {me} in a group chat with the user and {}. To ask another agent, mention it as @id; leave mentions out once you are done.\n\n",
            others.join(", ")
        );
        if !context.is_empty() {
            prompt.push_str("Said since your last reply:\n");
            prompt.push_str(&context.join("\n"));
            prompt.push_str("\n\n");
        }
        prompt.push_str("Answer this message:\n");
        prompt.push_str(&trigger.unwrap_or_else(|| turn.prompt.clone()));
        Ok(prompt)
    }

    fn context_since(
        &self,
        meta: &ConversationMeta,
        turn: &QueuedTurn,
    ) -> Result<(Vec<String>, Option<String>), ConversationError> {
        let records = self
            .store
            .conversation_events(&meta.id, 0, usize::MAX)
            .map_err(super::ops::store_error)?;
        let mut lines: Vec<String> = Vec::new();
        let mut trigger = None;
        for payload in records
            .iter()
            .filter(|record| record.get("type").and_then(Json::as_str) == Some("message.posted"))
            .filter_map(|record| record.get("payload"))
        {
            if payload.get("message_id").and_then(Json::as_str) == Some(turn.message_id.as_str()) {
                trigger = seed_line(payload);
                break;
            }
            let author = payload.get("author");
            let mine = author.and_then(|a| a.get("kind")).and_then(Json::as_str) == Some("agent")
                && author.and_then(|a| a.get("id")).and_then(Json::as_str)
                    == Some(turn.agent_id.as_str());
            if mine {
                lines.clear();
            } else if let Some(line) = seed_line(payload) {
                lines.push(line);
            }
        }
        let start = lines.len().saturating_sub(CONTEXT_MESSAGES);
        Ok((lines.split_off(start), trigger))
    }
}

fn not_member(agent_id: &str) -> ConversationError {
    ConversationError::new(
        404,
        "not_a_member",
        format!("agent {agent_id} is not in this group"),
    )
}
