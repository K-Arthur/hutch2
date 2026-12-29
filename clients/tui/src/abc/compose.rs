//! What the conversation composer's text means: a message to post, or one
//! of the slash actions the design lists (`/handoff`, `/add`, `/remove`,
//! `/lead`, `/answers`, `/rename`, `/archive`, `/stop`), and the `@` word
//! being typed for the member menu. Agents are named by `@id` or `@name`,
//! the way the daemon reads mentions.
use super::model::AgentRow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Composed {
    Message(String),
    Handoff {
        agent_id: String,
        task: String,
    },
    Add(String),
    Remove(String),
    Lead(String),
    /// `lead` or `mentions_only`.
    Answers(String),
    Rename(String),
    Archive,
    Stop,
}

pub const SLASH_HELP: &str = "/handoff @agent task · /add · /remove · /lead · /answers lead|mentions · /rename · /archive · /stop";

/// Reads the composer. `agents` are the agents a name may refer to.
pub fn parse(text: &str, agents: &[AgentRow]) -> Result<Composed, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("type a message first".to_string());
    }
    let Some(rest) = text.strip_prefix('/') else {
        return Ok(Composed::Message(text.to_string()));
    };
    let (command, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let args = args.trim();
    match command {
        "handoff" => handoff(args, agents),
        "add" => agent_arg(args, agents).map(Composed::Add),
        "remove" => agent_arg(args, agents).map(Composed::Remove),
        "lead" => agent_arg(args, agents).map(Composed::Lead),
        "answers" => answers(args),
        // Without a title, `/rename` opens the rename form.
        "rename" => Ok(Composed::Rename(args.to_string())),
        "archive" => Ok(Composed::Archive),
        "stop" => Ok(Composed::Stop),
        other => Err(format!("/{other} is not an action here · {SLASH_HELP}")),
    }
}

fn handoff(args: &str, agents: &[AgentRow]) -> Result<Composed, String> {
    let (who, task) = args.split_once(' ').unwrap_or((args, ""));
    let agent_id = agent_arg(who, agents)?;
    let task = task.trim();
    if task.is_empty() {
        return Err("/handoff needs a task after the agent".to_string());
    }
    Ok(Composed::Handoff {
        agent_id,
        task: task.to_string(),
    })
}

fn answers(args: &str) -> Result<Composed, String> {
    match args {
        "lead" => Ok(Composed::Answers("lead".to_string())),
        "mentions" | "mentions_only" => Ok(Composed::Answers("mentions_only".to_string())),
        _ => Err("/answers takes lead or mentions".to_string()),
    }
}

/// The agent an `@word` names, by id or name, ignoring ASCII case.
pub fn agent_arg(word: &str, agents: &[AgentRow]) -> Result<String, String> {
    let name = word.trim().trim_start_matches('@');
    if name.is_empty() {
        return Err("name an agent with @".to_string());
    }
    agents
        .iter()
        .find(|agent| agent.id.eq_ignore_ascii_case(name) || agent.name.eq_ignore_ascii_case(name))
        .map(|agent| agent.id.clone())
        .ok_or_else(|| format!("no agent called @{name}"))
}

/// The `@` word at the end of the draft, if the person is typing one.
pub fn mention_query(draft: &str) -> Option<&str> {
    let start = draft
        .rfind(|ch: char| ch.is_whitespace())
        .map_or(0, |at| at + 1);
    draft[start..].strip_prefix('@')
}

/// The members whose id or name starts with the typed word.
pub fn mention_matches<'a>(query: &str, members: &'a [AgentRow]) -> Vec<&'a AgentRow> {
    let query = query.to_ascii_lowercase();
    members
        .iter()
        .filter(|agent| {
            agent.id.to_ascii_lowercase().starts_with(&query)
                || agent.name.to_ascii_lowercase().starts_with(&query)
        })
        .collect()
}

/// Replaces the `@` word being typed with the chosen agent's id.
pub fn complete(draft: &str, agent_id: &str) -> String {
    let start = draft
        .rfind(|ch: char| ch.is_whitespace())
        .map_or(0, |at| at + 1);
    format!("{}@{agent_id} ", &draft[..start])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, name: &str) -> AgentRow {
        AgentRow {
            id: id.into(),
            name: name.into(),
            ..AgentRow::default()
        }
    }

    #[test]
    fn plain_text_is_a_message_and_slash_words_are_actions() {
        let agents = [agent("keeper", "Keeper"), agent("scout", "Scout")];
        assert_eq!(
            parse(" hello @scout ", &agents),
            Ok(Composed::Message("hello @scout".into()))
        );
        assert_eq!(
            parse("/handoff @Keeper book the flight", &agents),
            Ok(Composed::Handoff {
                agent_id: "keeper".into(),
                task: "book the flight".into()
            })
        );
        assert_eq!(
            parse("/answers mentions", &agents),
            Ok(Composed::Answers("mentions_only".into()))
        );
        assert_eq!(parse("/stop", &agents), Ok(Composed::Stop));
        assert!(
            parse("/handoff @keeper", &agents)
                .unwrap_err()
                .contains("task")
        );
        assert!(
            parse("/add @nobody", &agents)
                .unwrap_err()
                .contains("@nobody")
        );
        assert!(parse("/delete", &agents).is_err());
    }

    #[test]
    fn the_member_menu_follows_the_word_being_typed() {
        let members = [agent("ledger", "Ledger"), agent("scout", "Scout")];
        assert_eq!(mention_query("ask @Le"), Some("Le"));
        assert_eq!(mention_query("ask me"), None);
        let found = mention_matches("le", &members);
        assert_eq!(found.len(), 1);
        assert_eq!(complete("ask @Le", "ledger"), "ask @ledger ");
    }
}
