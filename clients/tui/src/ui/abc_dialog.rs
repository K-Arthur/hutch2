//! The dialogs of screens 46–58: pick lists, forms, yes-or-no questions and
//! the package review, drawn over whatever screen opened them.
use crate::abc::dialog::{Dialog, Form, Pick, PickItem, PickPurpose};
use crate::abc::model::Review;
use crate::app::App;
use crate::cell::CellBuffer;
use crate::cell::Line;
use crate::theme::Role;
use crate::ui::abc_common::{bold, dialog, span, wrapped};

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let Some(open) = &app.work.abc.dialog else {
        return;
    };
    let inner = 64usize.min(width.saturating_sub(8));
    match open {
        Dialog::Form(form) => dialog(
            buffer,
            app,
            (width, height),
            inner + 4,
            &form_lines(form, inner),
            Role::Focus,
        ),
        Dialog::Pick(pick) => dialog(
            buffer,
            app,
            (width, height),
            inner + 4,
            &pick_lines(pick, inner),
            Role::Focus,
        ),
        Dialog::Confirm { text, .. } => {
            let mut lines = wrapped(text, Role::Text, inner);
            lines.push(Line::new());
            let mut keys = Line::new();
            bold(&mut keys, "y", Role::Warning);
            span(&mut keys, " yes   ", Role::Secondary);
            bold(&mut keys, "n", Role::Text);
            span(&mut keys, " no", Role::Secondary);
            lines.push(keys);
            dialog(
                buffer,
                app,
                (width, height),
                inner + 4,
                &lines,
                Role::Warning,
            );
        }
        Dialog::Review { review, .. } => dialog(
            buffer,
            app,
            (width, height),
            inner + 4,
            &review_lines(review, inner),
            Role::Focus,
        ),
    }
}

fn error_line(lines: &mut Vec<Line>, error: &Option<String>, width: usize) {
    if let Some(error) = error {
        let role = if error.starts_with("sent ·") {
            Role::Secondary
        } else {
            Role::Error
        };
        lines.extend(wrapped(error, role, width));
    }
}

fn form_lines(form: &Form, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = Line::new();
    bold(&mut title, form.title.clone(), Role::Text);
    lines.push(title);
    for (index, (label, value)) in form.fields.iter().enumerate() {
        let focused = index == form.focused;
        let mut name = Line::new();
        span(&mut name, label.clone(), Role::Tertiary);
        lines.push(name);
        let mut input = Line::new();
        bold(&mut input, if focused { "> " } else { "  " }, Role::Primary);
        span(
            &mut input,
            format!("{value}{}", if focused { "▌" } else { "" }),
            Role::Text,
        );
        lines.push(input);
    }
    error_line(&mut lines, &form.error, width);
    let mut keys = Line::new();
    span(
        &mut keys,
        "tab next field · enter confirm · esc cancel",
        Role::Tertiary,
    );
    lines.push(keys);
    lines
}

fn pick_lines(pick: &Pick, width: usize) -> Vec<Line> {
    let mut lines = pick_head(pick, width);
    for (index, item) in pick.items.iter().enumerate() {
        lines.push(pick_item(pick, index, item));
    }
    if pick.purpose == PickPurpose::Group {
        let mut rule = Line::new();
        bold(&mut rule, "m ", Role::Text);
        span(&mut rule, "unaddressed messages go to ", Role::Tertiary);
        let answer = if pick.mentions_only {
            "nobody, @mentions only"
        } else {
            "the lead"
        };
        bold(&mut rule, answer, Role::Text);
        lines.push(rule);
    }
    error_line(&mut lines, &pick.error, width);
    let help = match (pick.purpose == PickPurpose::Group, pick.many()) {
        (true, _) => "↑↓ move · space choose · tab title · enter start · esc cancel",
        (false, true) => "↑↓ move · space choose · enter confirm · esc cancel",
        (false, false) => "↑↓ move · enter choose · esc cancel",
    };
    let mut keys = Line::new();
    span(&mut keys, help, Role::Tertiary);
    lines.push(keys);
    lines
}

fn pick_head(pick: &Pick, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = Line::new();
    bold(&mut title, pick.title.clone(), Role::Text);
    lines.push(title);
    if pick.purpose == PickPurpose::Group {
        let mut name = Line::new();
        span(&mut name, "title ", Role::Tertiary);
        let cursor = if pick.typing { "▌" } else { "" };
        span(
            &mut name,
            format!("{}{cursor}", pick.group_title),
            Role::Text,
        );
        lines.push(name);
        let note = "Space chooses an agent. The first one you choose leads. 2 to 8 agents.";
        lines.extend(wrapped(note, Role::Tertiary, width));
    }
    if pick.items.is_empty() && pick.error.is_none() {
        let mut line = Line::new();
        span(&mut line, "loading…", Role::Tertiary);
        lines.push(line);
    }
    lines
}

fn pick_item(pick: &Pick, index: usize, item: &PickItem) -> Line {
    let mut line = Line::new();
    span(
        &mut line,
        if index == pick.selected { "▸ " } else { "  " },
        Role::Focus,
    );
    let order = pick.chosen.iter().position(|id| id == &item.id);
    if pick.many() {
        span(
            &mut line,
            if order.is_some() { "[x] " } else { "[ ] " },
            Role::Primary,
        );
    }
    bold(&mut line, item.label.clone(), Role::Text);
    span(&mut line, format!("  {}", item.detail), Role::Secondary);
    if let (true, Some(order)) = (pick.many(), order) {
        let lead = pick.purpose == PickPurpose::Group && order == 0;
        let tag = format!("  {}{}", order + 1, if lead { " · lead" } else { "" });
        span(&mut line, tag, Role::Success);
    }
    line
}

fn review_lines(review: &Review, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = Line::new();
    let verb = match review.action.as_str() {
        "update" => "Update to",
        "install" => "Install",
        _ => "Cannot install",
    };
    bold(
        &mut title,
        format!("{verb} {} {}?", review.name, review.version),
        Role::Text,
    );
    span(&mut title, "  signature checked", Role::Success);
    lines.push(title);
    review_rows(&mut lines, review, width);
    lines.extend(action_note(review, width));
    lines
}

fn row(lines: &mut Vec<Line>, key: &str, value: String, role: Role) {
    let mut line = Line::new();
    span(&mut line, format!("{key:<14}"), Role::Tertiary);
    span(&mut line, value, role);
    lines.push(line);
}

fn review_rows(lines: &mut Vec<Line>, review: &Review, width: usize) {
    let (publisher, role) = if review.publisher.yours {
        ("your own key".to_string(), Role::Text)
    } else {
        let text = format!(
            "key {} · Hutch remembers this key for this package",
            review.publisher.fingerprint
        );
        (text, Role::Warning)
    };
    row(lines, "publisher", publisher, role);
    row(
        lines,
        "adds",
        format!("{} agents", review.agents.len()),
        Role::Text,
    );
    for word in &review.permission_words {
        lines.extend(wrapped(
            &format!("              · {word}"),
            Role::Text,
            width,
        ));
    }
    let (skills, role) = if review.missing_skills.is_empty() {
        ("none missing".to_string(), Role::Text)
    } else {
        let names = review.missing_skills.join(", ");
        (
            format!("{names} · not installed, so those steps stay off"),
            Role::Warning,
        )
    };
    row(lines, "needs skills", skills, role);
    let conflicts = if review.conflicts.is_empty() {
        "none".to_string()
    } else {
        review.conflicts.join(" · ")
    };
    row(lines, "conflicts", conflicts, Role::Text);
    let never = "memory, saved keys, workspace paths, triggers, model choice, chats or rules";
    row(lines, "never carries", never.to_string(), Role::Secondary);
}

fn action_note(review: &Review, width: usize) -> Vec<Line> {
    let text = match review.action.as_str() {
        "install" => "y installs · esc cancels",
        "update" => "y offers this newer version; u on the list accepts it · esc cancels",
        "already_installed" => "This exact version is already installed. esc closes.",
        "older_version" => "A newer version is already installed. esc closes.",
        "publisher_changed" => {
            "Signed by a different key than the installed package, so it is refused. esc closes."
        }
        _ => "esc closes.",
    };
    let mut lines = vec![Line::new()];
    lines.extend(wrapped(text, Role::Secondary, width));
    let mut digest = Line::new();
    let short: String = review.digest.chars().take(12).collect();
    span(&mut digest, format!("digest {short}…"), Role::Tertiary);
    lines.push(digest);
    lines
}
