//! Screens 66 and 67: an agent's job line, instructions and delegates, edited
//! in the terminal and saved with one keyed `PATCH /v1/agents/{id}`. The
//! editor starts from a fresh read of the agent, sends only the fields that
//! changed, and never decides for the daemon: its delegate checks only stop
//! a request the daemon would refuse anyway.
use serde_json::{Map, Value};

use super::model::AgentRow;
use crate::work::feed::FeedEditorDraft;

/// The daemon's limit on how many agents one agent may hand work to.
pub const MAX_DELEGATES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPart {
    Job,
    Instructions,
    Delegates,
}

impl EditorPart {
    pub fn next(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Job, true) | (Self::Delegates, false) => Self::Instructions,
            (Self::Instructions, true) | (Self::Job, false) => Self::Delegates,
            (Self::Delegates, true) | (Self::Instructions, false) => Self::Job,
        }
    }
}

/// One agent the edited agent could hand work to.
#[derive(Clone, Debug, PartialEq)]
pub struct DelegateChoice {
    pub id: String,
    pub label: String,
    pub job: String,
    pub tools: Option<usize>,
    /// A tool the choice has that the edited agent lacks; the daemon refuses
    /// such a delegate, so it cannot be picked.
    pub wider: Option<String>,
    /// Picked before but no longer an active agent.
    pub inactive: bool,
}

#[derive(Clone, Debug)]
pub struct AgentEditor {
    pub agent_id: String,
    /// The agent as the daemon last returned it; `None` until it loads.
    pub original: Option<AgentRow>,
    pub job: String,
    pub persona: FeedEditorDraft,
    pub delegates: Vec<String>,
    pub part: EditorPart,
    pub selected: usize,
    pub error: Option<String>,
    pub load_error: Option<String>,
    pub discard_armed: bool,
    pub saving: bool,
}

impl AgentEditor {
    pub fn loading(agent_id: &str) -> Self {
        Self {
            agent_id: agent_id.to_string(),
            original: None,
            job: String::new(),
            persona: FeedEditorDraft {
                content: String::new(),
                label: String::new(),
                cursor: 0,
            },
            delegates: Vec::new(),
            part: EditorPart::Instructions,
            selected: 0,
            error: None,
            load_error: None,
            discard_armed: false,
            saving: false,
        }
    }

    pub fn load(&mut self, row: AgentRow) {
        self.job = row.job_description.clone();
        let persona = row.persona.clone().unwrap_or_default();
        self.persona = FeedEditorDraft {
            cursor: persona.chars().count(),
            content: persona,
            label: String::new(),
        };
        self.delegates = row.delegates.clone();
        self.load_error = None;
        self.original = Some(row);
    }

    pub fn label(&self) -> &str {
        self.original
            .as_ref()
            .map_or(self.agent_id.as_str(), AgentRow::label)
    }

    /// The fields that differ from the loaded agent, as the PATCH body.
    /// `None` until the agent has loaded.
    pub fn changes(&self) -> Option<Map<String, Value>> {
        let original = self.original.as_ref()?;
        let mut body = Map::new();
        if self.job != original.job_description {
            body.insert("job_description".into(), Value::from(self.job.clone()));
        }
        if self.persona.content != original.persona.clone().unwrap_or_default() {
            body.insert("persona".into(), Value::from(self.persona.content.clone()));
        }
        if self.delegates != original.delegates {
            body.insert("delegates".into(), Value::from(self.delegates.clone()));
        }
        Some(body)
    }

    pub fn dirty(&self) -> bool {
        self.changes().is_some_and(|body| !body.is_empty())
    }

    /// Every active agent but this one, then any picked agent that is no
    /// longer active, so it can still be taken off.
    pub fn choices(&self, agents: &[AgentRow]) -> Vec<DelegateChoice> {
        let own = agents
            .iter()
            .find(|agent| agent.id == self.agent_id)
            .and_then(|agent| agent.tools.clone())
            .or_else(|| self.original.as_ref().and_then(|row| row.tools.clone()));
        let mut choices: Vec<DelegateChoice> = agents
            .iter()
            .filter(|agent| agent.id != self.agent_id && !agent.archived())
            .map(|agent| DelegateChoice {
                id: agent.id.clone(),
                label: agent.label().to_string(),
                job: agent.job_description.clone(),
                tools: agent.tools.as_ref().map(Vec::len),
                wider: wider_tool(own.as_deref(), agent.tools.as_deref()),
                inactive: false,
            })
            .collect();
        for id in &self.delegates {
            if !choices.iter().any(|choice| &choice.id == id) {
                choices.push(DelegateChoice {
                    id: id.clone(),
                    label: id.clone(),
                    job: String::new(),
                    tools: None,
                    wider: None,
                    inactive: true,
                });
            }
        }
        choices
    }

    /// Picks or drops the selected choice. A wider tool set, a fourth
    /// delegate or an inactive agent is refused here with the reason.
    pub fn toggle(&mut self, agents: &[AgentRow]) {
        let choices = self.choices(agents);
        let Some(choice) = choices.get(self.selected) else {
            return;
        };
        if let Some(at) = self.delegates.iter().position(|id| id == &choice.id) {
            self.delegates.remove(at);
            self.error = None;
            return;
        }
        self.error = if let Some(tool) = &choice.wider {
            Some(format!(
                "{} can use {tool}, which {} cannot.",
                choice.label,
                self.label()
            ))
        } else if choice.inactive {
            Some(format!("{} is not an active agent.", choice.label))
        } else if self.delegates.len() >= MAX_DELEGATES {
            Some(format!(
                "An agent can delegate to at most {MAX_DELEGATES} others. Drop one first."
            ))
        } else {
            self.delegates.push(choice.id.clone());
            None
        };
    }
}

/// The first tool `delegate` has that `own` lacks; unknown tool lists are
/// left for the daemon to judge.
fn wider_tool(own: Option<&[String]>, delegate: Option<&[String]>) -> Option<String> {
    let (own, delegate) = (own?, delegate?);
    delegate.iter().find(|tool| !own.contains(tool)).cloned()
}
