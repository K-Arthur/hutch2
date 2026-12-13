use std::fmt;

use crate::money::Money;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionClass {
    Read,
    Write,
    Send,
    Pay,
    Sign,
    Delete,
    Network,
    Execute,
    Install,
    Configure,
    Other,
}

impl ActionClass {
    pub const ALL: [Self; 11] = [
        Self::Read,
        Self::Write,
        Self::Send,
        Self::Pay,
        Self::Sign,
        Self::Delete,
        Self::Network,
        Self::Execute,
        Self::Install,
        Self::Configure,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Send => "send",
            Self::Pay => "pay",
            Self::Sign => "sign",
            Self::Delete => "delete",
            Self::Network => "network",
            Self::Execute => "execute",
            Self::Install => "install",
            Self::Configure => "configure",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.as_str() == value)
    }

    pub fn spends_money(self) -> bool {
        matches!(self, Self::Pay)
    }

    pub fn is_consequential(self) -> bool {
        !matches!(self, Self::Read)
    }
}

impl fmt::Display for ActionClass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    User,
    Bot,
    Scheduler,
    Channel,
    Relay,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Bot => "bot",
            Self::Scheduler => "scheduler",
            Self::Channel => "channel",
            Self::Relay => "relay",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub kind: ActorKind,
    pub id: String,
    pub bot_id: Option<String>,
    pub profile_id: Option<String>,
    pub display: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Path,
    Url,
    App,
    Domain,
    Recipient,
    Command,
    Other,
}

impl TargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Url => "url",
            Self::App => "app",
            Self::Domain => "domain",
            Self::Recipient => "recipient",
            Self::Command => "command",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    pub value: String,
    pub display: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub size_bytes: u64,
    pub content_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub user_participated: bool,
    pub same_recipients: bool,
    pub attachment_count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub class: ActionClass,
    pub tool: String,
    pub target: Target,
    pub intent: String,
    pub content_summary: Option<String>,
    pub recipients: Vec<String>,
    pub attachments: Vec<Attachment>,
    pub amount: Option<Money>,
    pub reversible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Context {
    pub run_id: String,
    pub session_id: Option<String>,
    pub backend: Option<String>,
    pub workspace: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub standing_rule_id: Option<String>,
    pub thread: Option<Thread>,
    pub cost_so_far: Money,
    pub policy_version: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyRequest {
    pub request_id: String,
    pub requested_at: String,
    pub actor: Actor,
    pub action: Action,
    pub context: Context,
}

impl PolicyRequest {
    pub fn validate(&self) -> Result<(), String> {
        require_text(&self.request_id, "request_id")?;
        require_text(&self.requested_at, "requested_at")?;
        require_text(&self.actor.id, "actor.id")?;
        require_text(&self.action.tool, "action.tool")?;
        require_text(&self.action.intent, "action.intent")?;
        require_text(&self.action.target.value, "action.target.value")?;
        require_text(&self.context.run_id, "context.run_id")?;
        require_text(&self.context.workspace, "context.workspace")?;
        version(&self.context.policy_version)?;
        for recipient in &self.action.recipients {
            require_text(recipient, "action.recipients[]")?;
        }
        if !self.context.cost_so_far.is_valid() {
            return Err("context.cost_so_far is inconsistent".to_string());
        }
        if let Some(amount) = self.action.amount
            && !amount.is_valid()
        {
            return Err("action.amount is inconsistent".to_string());
        }
        if self.action.class == ActionClass::Pay && self.action.amount.is_none() {
            return Err("a pay action must carry an amount".to_string());
        }
        Ok(())
    }
}

fn require_text(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() {
        Err(format!("{field} must not be empty"))
    } else {
        Ok(())
    }
}

fn version(value: &str) -> Result<(), String> {
    let parts = value.split('.').collect::<Vec<_>>();
    if parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.chars().all(|character| character.is_ascii_digit())
        })
    {
        Ok(())
    } else {
        Err("context.policy_version must be major.minor.patch".to_string())
    }
}
