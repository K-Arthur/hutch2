//! The boxes under a conversation's transcript: running and queued turns
//! with their tool lines, the messages marked for a hand-off, and the
//! member menu while an `@` word is typed.
use crate::abc::OpenConversation;
use crate::abc::compose;
use crate::app::App;
use crate::cell::Line;
use crate::theme::Role;
use crate::ui::abc_common::{Mark, bold, glyph, span, wrapped};

pub(super) fn turn_lines(app: &App, open: &OpenConversation) -> Vec<Line> {
    let mut lines = Vec::new();
    for turn in &open.conversation.open_turns {
        let running = turn.state == "running";
        let (g, role) = glyph(app, if running { Mark::Running } else { Mark::Idle });
        let mut line = Line::new();
        span(&mut line, format!("{g} "), role);
        bold(
            &mut line,
            app.work.abc.agent_label(&turn.agent_id),
            Role::Text,
        );
        span(
            &mut line,
            if running { " is working" } else { " is queued" },
            Role::Secondary,
        );
        if let Some(run) = &turn.run_id {
            span(&mut line, format!(" · run {run}"), Role::Tertiary);
        }
        lines.push(line);
        for tool in open
            .tools
            .iter()
            .filter(|tool| Some(&tool.run_id) == turn.run_id.as_ref())
        {
            let mut row = Line::new();
            span(
                &mut row,
                format!("    ≡ {} · {}", tool.name, tool.status),
                Role::Secondary,
            );
            lines.push(row);
        }
    }
    let mut hint = Line::new();
    span(
        &mut hint,
        "esc stops the running turns and drops queued ones",
        Role::Tertiary,
    );
    lines.push(hint);
    lines
}

pub(super) fn marked_lines(app: &App, open: &OpenConversation, width: usize) -> Vec<Line> {
    let (g, role) = glyph(app, Mark::Handed);
    let mut head = Line::new();
    bold(&mut head, format!("{g} HAND OFF TO A JOB"), role);
    span(
        &mut head,
        format!(
            "  {} of 20 marked · /handoff @agent task",
            open.marked.len()
        ),
        Role::Tertiary,
    );
    let mut lines = vec![head];
    for message in open
        .messages
        .iter()
        .filter(|message| open.marked.contains(&message.id))
    {
        let who = match message.author.kind.as_str() {
            "user" => "You".to_string(),
            _ => app
                .work
                .abc
                .agent_label(message.author.id.as_deref().unwrap_or("")),
        };
        let mut line = Line::new();
        span(
            &mut line,
            format!("· {who}: {}", message.text.lines().next().unwrap_or("")),
            Role::Text,
        );
        lines.push(line);
    }
    lines.extend(wrapped("Only marked messages travel. The agent starts in a new job conversation that links back here.", Role::Tertiary, width));
    lines
}

pub(super) fn mention_lines(app: &App, open: &OpenConversation) -> Option<Vec<Line>> {
    let query = compose::mention_query(&open.draft)?;
    let members = app.open_members();
    let matches = compose::mention_matches(query, &members);
    if matches.is_empty() {
        return None;
    }
    let mut head = Line::new();
    bold(&mut head, "ADDRESS A MEMBER (@)", Role::Tertiary);
    span(&mut head, "  ↑↓ select · tab insert", Role::Tertiary);
    let mut lines = vec![head];
    let lead = open.conversation.lead_agent_id.as_deref();
    for (index, agent) in matches.iter().enumerate() {
        let mut line = Line::new();
        span(
            &mut line,
            if index == open.mention.min(matches.len() - 1) {
                "▸ "
            } else {
                "  "
            },
            Role::Focus,
        );
        bold(&mut line, format!("@{}", agent.id), Role::Text);
        span(
            &mut line,
            format!("  {}", agent.job_description),
            Role::Secondary,
        );
        span(
            &mut line,
            if lead == Some(agent.id.as_str()) {
                "  · lead"
            } else {
                ""
            },
            Role::Success,
        );
        lines.push(line);
    }
    Some(lines)
}
