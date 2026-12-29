//! Screens 52–55: one conversation. Messages oldest first, the turns that
//! are running or queued with their tool lines, the hand-off card of a job,
//! marked messages, the member menu, edge states and the composer.
use crate::abc::compose;
use crate::abc::model::{HandoffNote, Message};
use crate::abc::{Connection, OpenConversation};
use crate::app::App;
use crate::cell::{CellBuffer, Line};
use crate::theme::Role;
use crate::ui::abc_common::{
    Mark, bold, boxed, draw_lines, glyph, header, members_line, span, wrapped,
};
use crate::ui::abc_list::kind_word;
use crate::ui::abc_thread_boxes::{marked_lines, mention_lines, turn_lines};
use crate::ui::chrome::{reserve_footer, screen_frame};

const HINTS: [(&str, &str); 6] = [
    ("enter", "send"),
    ("@", "members"),
    ("/", "actions"),
    ("alt+↑↓", "pick"),
    ("space", "mark"),
    ("esc", "stop · back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 24 || frame.height < 12 {
        return;
    }
    let bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let (x, w) = (frame.x + 2, frame.width.saturating_sub(4));
    let Some(open) = &app.work.abc.open else {
        let mut line = Line::new();
        span(&mut line, "Opening the conversation…", Role::Secondary);
        draw_lines(buffer, x, frame.y + 1, w, &[line]);
        return;
    };
    let mut y = frame.y + top(buffer, app, open, (x, frame.y, w));
    let below = below_lines(app, open, w.saturating_sub(4));
    let below_h: usize = below.iter().map(|(lines, _)| lines.len() + 3).sum();
    let space = bottom.saturating_sub(y + below_h);
    let transcript = transcript_lines(app, open, w);
    let start = window_start(&transcript, open.cursor, space);
    let shown: Vec<Line> = transcript
        .iter()
        .skip(start)
        .take(space)
        .map(|(line, _)| line.clone())
        .collect();
    draw_lines(buffer, x, y, w, &shown);
    y = bottom.saturating_sub(below_h);
    for (lines, border) in below {
        y += boxed(buffer, app, (x, y, w), &lines, border) + 1;
    }
}

fn top(
    buffer: &mut CellBuffer,
    app: &App,
    open: &OpenConversation,
    rect: (usize, usize, usize),
) -> usize {
    let conversation = &open.conversation;
    let title = format!("{} · {}", conversation.title, kind_word(&conversation.kind));
    let live = match &open.connection {
        Connection::Live => "live",
        Connection::Connecting => "connecting",
        Connection::Lost(_) => "reconnecting",
    };
    let first = match (
        conversation.kind.as_str(),
        conversation.mention_rule.as_str(),
    ) {
        ("group", "mentions_only") => "Only @mentioned members answer".to_string(),
        ("group", _) => "The lead answers unaddressed messages".to_string(),
        ("job", _) => "Started from a hand-off · alt+p goes back there".to_string(),
        _ => "Direct conversation".to_string(),
    };
    let sub = format!("{first} · {} messages · {live}", conversation.message_count);
    let mut used = header(
        buffer,
        app,
        rect,
        &title,
        &members_line(app, conversation),
        &sub,
    ) + 1;
    if let Some(note) = &open.handoff {
        let lines = handoff_lines(app, note, rect.2);
        used += boxed(
            buffer,
            app,
            (rect.0, rect.1 + used, rect.2),
            &lines,
            Role::Focus,
        ) + 1;
    }
    used
}

fn handoff_lines(app: &App, note: &HandoffNote, width: usize) -> Vec<Line> {
    let (g, role) = glyph(app, Mark::Handed);
    let mut head = Line::new();
    let from = note.from_chat.to_uppercase();
    bold(&mut head, format!("{g} HANDED OFF FROM {from}"), role);
    span(
        &mut head,
        "  only what is listed was passed",
        Role::Secondary,
    );
    let mut lines = vec![head];
    for item in &note.items {
        let mut line = Line::new();
        let first = item.content.lines().next().unwrap_or("");
        let text = if first.is_empty() {
            item.label.clone()
        } else {
            format!("{}: {first}", item.label)
        };
        span(&mut line, format!("· {text}"), Role::Text);
        lines.push(line);
    }
    let rest = format!("Nothing else from {} came with it.", note.from_chat);
    lines.extend(wrapped(&rest, Role::Tertiary, width));
    lines
}

/// The transcript as lines, each tagged with the message it belongs to.
fn transcript_lines(app: &App, open: &OpenConversation, width: usize) -> Vec<(Line, usize)> {
    let mut out = Vec::new();
    for (index, message) in open.messages.iter().enumerate() {
        let picked = open.cursor == Some(index);
        let marked = open.marked.contains(&message.id);
        out.push((message_head(app, message, picked, marked), index));
        let indent = if message.author.kind == "user" { 2 } else { 4 };
        for line in wrapped(&message.text, Role::Text, width.saturating_sub(indent)) {
            let mut padded = Line::new();
            span(&mut padded, " ".repeat(indent), Role::Text);
            padded.extend(line);
            out.push((padded, index));
        }
        out.push((Line::new(), index));
    }
    if open.messages.is_empty() {
        let mut line = Line::new();
        span(
            &mut line,
            "No messages yet. Type below and press enter.",
            Role::Tertiary,
        );
        out.push((line, 0));
    }
    out
}

fn message_head(app: &App, message: &Message, picked: bool, marked: bool) -> Line {
    let mut line = Line::new();
    span(&mut line, if picked { "▸ " } else { "" }, Role::Focus);
    match message.author.kind.as_str() {
        "user" => {
            bold(&mut line, "› You", Role::Primary);
        }
        "hutch" => bold(&mut line, "Hutch", Role::Secondary),
        _ => {
            let id = message.author.id.as_deref().unwrap_or("");
            bold(
                &mut line,
                format!("  [{}]", app.work.abc.agent_label(id)),
                Role::Text,
            );
            span(&mut line, " bot", Role::Tertiary);
        }
    }
    let time: String = message
        .created_at
        .split('T')
        .nth(1)
        .unwrap_or("")
        .chars()
        .take(5)
        .collect();
    span(&mut line, format!(" · {time}"), Role::Tertiary);
    if marked {
        span(&mut line, " · [x] marked", Role::Success);
    }
    line
}

/// The first line to show so the picked message, or the end, is in view.
fn window_start(lines: &[(Line, usize)], cursor: Option<usize>, space: usize) -> usize {
    let end = match cursor {
        Some(picked) => lines
            .iter()
            .rposition(|(_, index)| *index == picked)
            .map_or(lines.len(), |at| at + 1),
        None => lines.len(),
    };
    end.saturating_sub(space)
}

/// What sits under the transcript, top to bottom, with each box's border.
fn below_lines(app: &App, open: &OpenConversation, width: usize) -> Vec<(Vec<Line>, Role)> {
    let mut boxes = Vec::new();
    if !open.conversation.open_turns.is_empty() {
        boxes.push((turn_lines(app, open), Role::Tertiary));
    }
    if let Connection::Lost(why) = &open.connection {
        let (g, role) = glyph(app, Mark::Waiting);
        let mut head = Line::new();
        span(&mut head, format!("{g} "), role);
        bold(
            &mut head,
            format!("Live updates stopped · reconnecting from #{}", open.seq),
            Role::Text,
        );
        let mut lines = vec![head];
        lines.extend(wrapped(
            &format!("Messages you send wait in the queue and nothing is lost. ({why})"),
            Role::Tertiary,
            width,
        ));
        boxes.push((lines, Role::Warning));
    }
    if let Some(error) = &open.error {
        let (g, role) = glyph(app, Mark::Refused);
        let mut head = Line::new();
        span(&mut head, format!("{g} "), role);
        bold(&mut head, error.clone(), Role::Text);
        let mut lines = vec![head];
        lines.extend(wrapped(
            "Your text stays in the composer; press enter to try again.",
            Role::Tertiary,
            width,
        ));
        boxes.push((lines, Role::Error));
    }
    if !open.marked.is_empty() {
        boxes.push((marked_lines(app, open, width), Role::Focus));
    }
    if let Some(menu) = mention_lines(app, open) {
        boxes.push((menu, Role::Focus));
    }
    boxes.push((composer_lines(app, open, width), Role::Focus));
    boxes
}

fn composer_lines(app: &App, open: &OpenConversation, width: usize) -> Vec<Line> {
    if open.conversation.archived {
        let (g, role) = glyph(app, Mark::Idle);
        let mut line = Line::new();
        span(&mut line, format!("{g} "), role);
        span(
            &mut line,
            "Archived · read only · its turns were stopped · r restores it · esc back",
            Role::Secondary,
        );
        return vec![line];
    }
    let mut line = Line::new();
    bold(&mut line, "> ", Role::Primary);
    if open.draft.is_empty() {
        span(
            &mut line,
            "Message, @member, or / for actions",
            Role::Tertiary,
        );
    } else {
        // The end of a long draft stays in view while typing.
        let room = width.saturating_sub(4);
        let count = open.draft.chars().count();
        let tail: String = open
            .draft
            .chars()
            .skip(count.saturating_sub(room))
            .collect();
        span(&mut line, format!("{tail}▌"), Role::Text);
    }
    let mut hint = Line::new();
    let state = if open.sending {
        "sending…"
    } else {
        compose::SLASH_HELP
    };
    span(&mut hint, state, Role::Tertiary);
    vec![line, hint]
}
