//! Screen 50: conversations, newest first, with the kind filter, the
//! archived switch and a typed filter over titles and last messages.
use crate::abc::KindFilter;
use crate::abc::model::Conversation;
use crate::app::App;
use crate::cell::{CellBuffer, Line};
use crate::theme::Role;
use crate::ui::abc_common::{
    Mark, bold, boxed, conversation_mark, draw_lines, glyph, header, members_line, push_right,
    span, when,
};
use crate::ui::chrome::{reserve_footer, screen_frame};

const HINTS: [(&str, &str); 7] = [
    ("↑↓", "move"),
    ("enter", "open"),
    ("n", "new direct"),
    ("g", "new group"),
    ("/", "filter"),
    ("i", "bring in old chats"),
    ("esc", "back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 24 || frame.height < 10 {
        return;
    }
    let bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let (x, w) = (frame.x + 2, frame.width.saturating_sub(4));
    let abc = &app.work.abc;
    let running = abc
        .conversations
        .iter()
        .filter(|c| conversation_mark(app, c) == Mark::Running)
        .count();
    let waiting = abc
        .conversations
        .iter()
        .filter(|c| conversation_mark(app, c) == Mark::Waiting)
        .count();
    let title = format!("Conversations · {}", abc.conversations.len());
    let right = format!("{running} running · {waiting} waiting on you");
    let sub = "Direct chats and groups keep their history. A job opens from a hand-off.";
    let mut y = frame.y + header(buffer, app, (x, frame.y, w), &title, &right, sub);
    draw_lines(buffer, x, y, w, &[filter_line(app, w), search_line(app)]);
    y += 3;
    let rows = abc.visible_conversations();
    if let Some(message) = empty_text(app, rows.len()) {
        draw_lines(
            buffer,
            x,
            y,
            w,
            &[{
                let mut l = Line::new();
                span(&mut l, message, Role::Secondary);
                l
            }],
        );
    }
    let per_row = 6;
    let visible = (bottom.saturating_sub(y) / per_row).max(1);
    let selected = abc.list_selected.min(rows.len().saturating_sub(1));
    let first = (selected + 1).saturating_sub(visible);
    for (offset, conversation) in rows.iter().skip(first).take(visible).enumerate() {
        let lines = row_lines(
            app,
            conversation,
            first + offset == selected,
            w.saturating_sub(4),
        );
        let border = if first + offset == selected {
            Role::Focus
        } else {
            Role::Tertiary
        };
        y += boxed(buffer, app, (x, y, w), &lines, border) + 1;
    }
}

fn empty_text(app: &App, count: usize) -> Option<String> {
    let abc = &app.work.abc;
    if let Some(error) = &abc.conversations_error {
        return Some(format!("The daemon refused the list: {error}"));
    }
    if count > 0 {
        return None;
    }
    Some(if abc.conversations_loading {
        "Loading conversations…".to_string()
    } else if !abc.filter.is_empty() {
        format!("No conversation matches \"{}\".", abc.filter)
    } else {
        "No conversations yet. n starts a direct chat, g a group.".to_string()
    })
}

fn filter_line(app: &App, width: usize) -> Line {
    let abc = &app.work.abc;
    let mut line = Line::new();
    bold(&mut line, "f ", Role::Text);
    for kind in [
        KindFilter::All,
        KindFilter::Direct,
        KindFilter::Group,
        KindFilter::Job,
    ] {
        if kind == abc.kind {
            bold(&mut line, format!("[{}] ", kind.label()), Role::Text);
        } else {
            span(&mut line, format!("{} ", kind.label()), Role::Tertiary);
        }
    }
    let mut right = Line::new();
    bold(&mut right, "a ", Role::Text);
    span(
        &mut right,
        if abc.list_archived {
            "archived: on"
        } else {
            "archived: off"
        },
        Role::Tertiary,
    );
    push_right(&mut line, &right, width);
    line
}

fn search_line(app: &App) -> Line {
    let abc = &app.work.abc;
    let mut line = Line::new();
    bold(&mut line, "> ", Role::Primary);
    if abc.filtering || !abc.filter.is_empty() {
        span(
            &mut line,
            format!("{}{}", abc.filter, if abc.filtering { "▌" } else { "" }),
            Role::Text,
        );
        span(
            &mut line,
            format!(
                "   {} of {} shown",
                abc.visible_conversations().len(),
                abc.conversations.len()
            ),
            Role::Tertiary,
        );
    } else {
        span(
            &mut line,
            "/ filters by title or last message",
            Role::Tertiary,
        );
    }
    line
}

fn row_lines(app: &App, conversation: &Conversation, selected: bool, width: usize) -> Vec<Line> {
    let mark = conversation_mark(app, conversation);
    let (g, role) = glyph(app, mark);
    let mut top = Line::new();
    span(&mut top, if selected { "▸ " } else { "  " }, Role::Focus);
    span(&mut top, format!("{g} "), role);
    bold(&mut top, conversation.title.clone(), Role::Text);
    span(
        &mut top,
        format!(" · {}", kind_word(&conversation.kind)),
        Role::Tertiary,
    );
    let mut right = Line::new();
    match mark {
        Mark::Running => span(&mut right, "running  ", Role::Success),
        Mark::Waiting => span(&mut right, "waiting on you  ", Role::Warning),
        _ => {}
    }
    span(&mut right, when(&conversation.updated_at), Role::Tertiary);
    push_right(&mut top, &right, width);
    let mut members = Line::new();
    span(
        &mut members,
        format!("    {}", members_line(app, conversation)),
        Role::Secondary,
    );
    let mut last = Line::new();
    let preview =
        conversation
            .last_message
            .as_ref()
            .map_or("no messages yet".to_string(), |message| {
                let who = match message.author.kind.as_str() {
                    "user" => "You".to_string(),
                    _ => app
                        .work
                        .abc
                        .agent_label(message.author.id.as_deref().unwrap_or("")),
                };
                format!("{who}: {}", message.text.lines().next().unwrap_or(""))
            });
    span(&mut last, format!("    {preview}"), Role::Tertiary);
    vec![top, members, last]
}

pub fn kind_word(kind: &str) -> &str {
    match kind {
        "dm" => "direct",
        other => other,
    }
}
