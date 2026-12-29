//! Screens 66 and 67: an agent's job line, instructions and delegates.
use crate::abc::editor::{AgentEditor, DelegateChoice, EditorPart};
use crate::app::App;
use crate::cell::{CellBuffer, Line};
use crate::theme::Role;
use crate::ui::abc_common::{bold, boxed, draw_lines, header, push_right, span, wrapped};
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel};
use crate::ui::feed_editor::draw_content;

const TEXT_HINTS: [(&str, &str); 4] = [
    ("tab", "next part"),
    ("enter", "new line"),
    ("ctrl+s", "save"),
    ("esc", "close"),
];
const JOB_HINTS: [(&str, &str); 4] = [
    ("tab", "next part"),
    ("enter", "save"),
    ("ctrl+s", "save"),
    ("esc", "close"),
];
const DELEGATE_HINTS: [(&str, &str); 5] = [
    ("↑↓", "move"),
    ("space", "pick"),
    ("tab", "next part"),
    ("ctrl+s", "save"),
    ("esc", "close"),
];
const SUB: &str = "Saved to the agent on ctrl+s · the desktop app shows the same text";

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 24 || frame.height < 10 {
        return;
    }
    let Some(editor) = app.work.abc.editor.as_ref() else {
        return;
    };
    let mut bottom = reserve_footer(buffer, app, &frame, hints(editor.part), false);
    let (x, w) = (frame.x + 2, frame.width.saturating_sub(4));
    let title = format!("Assistants › {} · instructions", editor.label());
    let y = frame.y
        + header(
            buffer,
            app,
            (x, frame.y, w),
            &title,
            state_word(editor),
            SUB,
        )
        + 1;
    if let Some(prompt) = app.agent_editor_prompt() {
        bottom = bottom.saturating_sub(1);
        let mut line = Line::new();
        span(&mut line, format!("! {prompt}"), Role::Warning);
        draw_lines(buffer, x, bottom, w, &[line]);
    }
    if editor.original.is_none() {
        let text = match &editor.load_error {
            Some(error) => format!("Could not read the agent: {error}. esc goes back."),
            None => format!("Reading {} from the daemon…", editor.agent_id),
        };
        draw_lines(buffer, x, y, w, &wrapped(&text, Role::Secondary, w));
        return;
    }
    let y = y + boxed(
        buffer,
        app,
        (x, y, w),
        &job_lines(editor, w),
        border(editor, EditorPart::Job),
    );
    let delegates = delegate_lines(app, editor, w.saturating_sub(4));
    let room = bottom.saturating_sub(y + 1);
    let keep = delegates.len().min(room.saturating_sub(6)).max(2);
    let instructions_h = room.saturating_sub(keep + 2).max(3);
    instructions_box(buffer, app, editor, (x, y, w), instructions_h);
    let y = y + instructions_h;
    if y + 3 <= bottom {
        boxed(
            buffer,
            app,
            (x, y, w),
            &delegates[..keep.min(bottom - y - 2)],
            border(editor, EditorPart::Delegates),
        );
    }
}

fn hints(part: EditorPart) -> &'static [(&'static str, &'static str)] {
    match part {
        EditorPart::Job => &JOB_HINTS,
        EditorPart::Instructions => &TEXT_HINTS,
        EditorPart::Delegates => &DELEGATE_HINTS,
    }
}

fn state_word(editor: &AgentEditor) -> &'static str {
    if editor.saving {
        "saving…"
    } else if editor.dirty() {
        "unsaved changes"
    } else {
        "no changes"
    }
}

fn border(editor: &AgentEditor, part: EditorPart) -> Role {
    if editor.part == part {
        Role::Focus
    } else {
        Role::Tertiary
    }
}

fn section(title: &str, right: &str, width: usize) -> Line {
    let mut line = Line::new();
    bold(&mut line, title, Role::Secondary);
    let mut note = Line::new();
    span(&mut note, right, Role::Tertiary);
    push_right(&mut line, &note, width);
    line
}

fn job_lines(editor: &AgentEditor, width: usize) -> Vec<Line> {
    let inner = width.saturating_sub(4);
    let focused = editor.part == EditorPart::Job;
    let mut input = Line::new();
    span(&mut input, if focused { "> " } else { "  " }, Role::Primary);
    span(&mut input, editor.job.clone(), Role::Text);
    if focused {
        span(&mut input, "▌", Role::Primary);
    }
    vec![
        section("JOB", "one line · shown on the roster", inner),
        input,
    ]
}

fn instructions_box(
    buffer: &mut CellBuffer,
    app: &App,
    editor: &AgentEditor,
    rect: (usize, usize, usize),
    height: usize,
) {
    let (x, y, w) = rect;
    let focused = editor.part == EditorPart::Instructions;
    let draft = &editor.persona;
    draw_panel(
        buffer,
        x,
        y,
        w,
        height,
        PanelStyle::new(
            Role::Panel,
            border(editor, EditorPart::Instructions),
            app.unicode,
            focused,
        ),
    );
    let right = format!(
        "{} lines · {} characters",
        draft.line_count(),
        draft.content.chars().count()
    );
    draw_lines(
        buffer,
        x + 2,
        y + 1,
        w.saturating_sub(4),
        &[section("INSTRUCTIONS", &right, w.saturating_sub(4))],
    );
    let body_h = height.saturating_sub(3);
    draw_content(
        buffer,
        x + 2,
        y + 2,
        w.saturating_sub(4),
        body_h,
        &draft.content,
        draft.cursor,
        focused,
    );
}

fn delegate_lines(app: &App, editor: &AgentEditor, width: usize) -> Vec<Line> {
    let right = format!("up to 3 · never wider tools than {}", editor.label());
    let mut lines = vec![section("DELEGATES TO", &right, width)];
    // The reason for a refusal sits under the title so a short screen keeps it.
    if let Some(error) = &editor.error {
        let mut line = Line::new();
        span(&mut line, format!("✕ {error}"), Role::Error);
        lines.push(line);
    }
    let choices = editor.choices(&app.work.abc.agents);
    if choices.is_empty() {
        let mut line = Line::new();
        span(
            &mut line,
            "No other active agents to hand work to.",
            Role::Tertiary,
        );
        lines.push(line);
    }
    let focused = editor.part == EditorPart::Delegates;
    for (index, choice) in choices.iter().enumerate() {
        let picked = editor.delegates.contains(&choice.id);
        lines.push(choice_line(
            choice,
            editor.label(),
            picked,
            focused && index == editor.selected,
        ));
    }
    lines
}

fn choice_line(choice: &DelegateChoice, owner: &str, picked: bool, selected: bool) -> Line {
    let blocked = choice.wider.is_some() || choice.inactive;
    let mut line = Line::new();
    span(&mut line, if selected { "› " } else { "  " }, Role::Focus);
    let mark = match (picked, blocked) {
        (true, _) => "[x]",
        (false, true) => " – ",
        (false, false) => "[ ]",
    };
    span(
        &mut line,
        format!("{mark} "),
        if blocked && !picked {
            Role::Tertiary
        } else {
            Role::Primary
        },
    );
    let name_role = if blocked && !picked {
        Role::Tertiary
    } else {
        Role::Text
    };
    bold(&mut line, format!("{}  ", choice.label), name_role);
    let note = match (&choice.wider, choice.inactive, choice.tools) {
        (Some(tool), _, _) => format!("can use {tool}, which {owner} cannot"),
        (None, true, _) => "not an active agent; space drops it".to_string(),
        (None, false, tools) => {
            let count = tools.map(|n| format!("{n} tool{}", if n == 1 { "" } else { "s" }));
            [
                Some(choice.job.clone()).filter(|job| !job.is_empty()),
                count,
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
        }
    };
    span(&mut line, note, Role::Secondary);
    line
}
