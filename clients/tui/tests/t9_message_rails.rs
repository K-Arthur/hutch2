//! Your message and the bot's work must not look alike (Figma: "Telling your
//! messages from the bot's work", approved). A heavy primary rail and a `›`
//! prompt mark your message; the bot's tool calls and reply sit one cell in,
//! behind a thin grey rail, and the reply has no outline.
mod support;

use hutch_tui::app::{App, Screen};
use hutch_tui::cell::CellBuffer;
use hutch_tui::theme::Role;
use hutch_tui::ui;
use serde_json::json;
use support::t3::press;
use support::t4::chunk_record;
use support::*;

const PROMPT: &str = "Clean up the duplicate receipts in my files";
const REPLY: &str = "Found three duplicate receipts and removed them.";

fn tool_events() -> Vec<serde_json::Value> {
    vec![
        json!({
            "type": "tool.proposed", "run_seq": 1, "store_seq": 1,
            "occurred_at": "2026-12-15T12:00:01.000Z",
            "payload": {"tool_call_id": "t-1", "tool_name": "file.read",
                "raw_input": {"path": "receipts.txt"}}
        }),
        json!({
            "type": "tool.executed", "run_seq": 2, "store_seq": 2,
            "occurred_at": "2026-12-15T12:00:01.500Z",
            "payload": {"tool_call_id": "t-1", "tool_name": "file.read",
                "receipt": {"receipt_id": "receipt-t-1", "kind": "execution",
                    "tool_call_id": "t-1", "approval_id": null, "outcome": "executed",
                    "source_form": "embedded"}}
        }),
    ]
}

fn chat(unicode: bool, with_tool: bool) -> App {
    let mut app = base_app();
    app.unicode = unicode;
    let mut events = if with_tool { tool_events() } else { Vec::new() };
    events.push(chunk_record(3, REPLY));
    let run = run_summary("run-1", "completed", true, PROMPT);
    set_chat_run(&mut app, detail(run, events), Vec::new());
    app.screen = Screen::Chat;
    app
}

struct Frame {
    buffer: CellBuffer,
    lines: Vec<String>,
}

impl Frame {
    fn of(app: &App, width: usize, height: usize) -> Self {
        let buffer = ui::render(app, width, height);
        let lines = buffer.lines();
        Self { buffer, lines }
    }

    fn row_with(&self, needle: &str) -> usize {
        self.lines
            .iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no row with {needle:?}:\n{}", self.lines.join("\n")))
    }

    fn col_of(&self, row: usize, ch: char) -> usize {
        self.lines[row]
            .chars()
            .position(|c| c == ch)
            .unwrap_or_else(|| panic!("no {ch:?} on row {row}:\n{}", self.lines.join("\n")))
    }

    fn ch(&self, col: usize, row: usize) -> char {
        self.buffer.get(col, row).map_or('?', |cell| cell.ch)
    }

    fn style(&self, col: usize, row: usize) -> hutch_tui::cell::Style {
        self.buffer.get(col, row).expect("cell").style
    }
}

#[test]
fn your_message_has_a_heavy_primary_rail_a_prompt_and_no_outline() {
    let frame = Frame::of(&chat(true, true), 120, 40);
    let header = frame.row_with("You  12:00");
    let rail = frame.col_of(header, '┃');
    let body = header + 1;
    assert!(
        frame.lines[body].contains(PROMPT),
        "{}",
        frame.lines.join("\n")
    );
    assert_eq!(frame.ch(rail + 2, header), '›', "prompt after the rail");
    for row in [header, body] {
        assert_eq!(frame.ch(rail, row), '┃', "rail on row {row}");
        let style = frame.style(rail, row);
        assert_eq!(style.fg, Role::Primary, "rail is the primary colour");
        assert!(style.bold, "rail is bold");
        assert!(
            style.fg_rgb.is_none(),
            "rail uses a theme role, not a fixed colour"
        );
        assert_eq!(style.bg, Role::Raised, "your message keeps the Raised fill");
        assert_eq!(
            frame.style(rail + 20, row).bg,
            Role::Raised,
            "fill runs across the row"
        );
    }
    // No outline of its own: the row above the message is not a top border at the rail.
    assert_ne!(frame.ch(rail, header.saturating_sub(1)), '┌');
    assert_ne!(frame.ch(rail, body + 1), '└');
}

#[test]
fn the_bots_reply_sits_one_cell_in_behind_a_thin_grey_rail_with_no_outline() {
    let frame = Frame::of(&chat(true, false), 120, 40);
    let you = frame.row_with("You  12:00");
    let rail = frame.col_of(you, '┃');
    let header = frame.row_with("Hutch  bot");
    let body = frame.row_with(REPLY);
    assert_eq!(
        body,
        header + 1,
        "the reply follows its header with no border row"
    );
    for row in [header, body] {
        assert_eq!(frame.ch(rail, row), '│', "thin rail on row {row}");
        let style = frame.style(rail, row);
        assert_eq!(style.fg, Role::Tertiary, "thin rail is Tertiary");
        assert!(style.fg_rgb.is_none());
        assert_eq!(frame.ch(rail + 1, row), ' ');
    }
    assert_eq!(
        frame.ch(rail + 2, header),
        '[',
        "the bot badge starts one cell in"
    );
    assert_eq!(
        frame.ch(rail + 2, body),
        'F',
        "the reply text starts one cell in"
    );
    assert_ne!(
        frame.ch(rail, header - 1),
        '┌',
        "the reply has no top border"
    );
    assert_ne!(
        frame.ch(rail, body + 1),
        '└',
        "the reply has no bottom border"
    );
}

#[test]
fn a_tool_call_keeps_its_card_but_sits_indented_behind_the_same_rail() {
    let frame = Frame::of(&chat(true, true), 120, 40);
    let you = frame.row_with("You  12:00");
    let rail = frame.col_of(you, '┃');
    let body = you + 1;
    let tool_top = body + 1;
    assert_eq!(frame.ch(rail, tool_top), '│', "rail beside the card");
    assert_eq!(frame.style(rail, tool_top).fg, Role::Tertiary);
    assert_eq!(
        frame.ch(rail + 2, tool_top),
        '┌',
        "the card keeps its outline, one cell in"
    );
    let name = frame.row_with("file.read");
    assert_eq!(frame.ch(rail, name), '│');
    let reply = frame.row_with("Hutch  bot");
    assert_eq!(
        frame.ch(rail, reply),
        '│',
        "tool call and reply read as one run of work"
    );
}

#[test]
fn ascii_mode_uses_pipe_prompt_and_colon_rails() {
    let frame = Frame::of(&chat(false, true), 120, 40);
    let header = frame.row_with("You  12:00");
    // The sidebar divider is also a '|', so find the rail from "| > You".
    let rail = frame.lines[header]
        .find("| > You")
        .map(|byte| frame.lines[header][..byte].chars().count())
        .expect("a rail, a space-separated prompt and the label");
    assert_eq!(frame.ch(rail, header), '|', "ASCII user rail");
    assert_eq!(frame.ch(rail + 2, header), '>', "ASCII prompt");
    assert_eq!(frame.style(rail, header).fg, Role::Primary);
    assert!(frame.style(rail, header).bold);
    let reply = frame.row_with("Hutch  bot");
    assert_eq!(frame.ch(rail, reply), ':', "ASCII bot rail");
    assert_eq!(frame.style(rail, reply).fg, Role::Tertiary);
    let every_rail_row: String = (header..=frame.row_with(REPLY))
        .map(|row| frame.ch(rail, row))
        .collect();
    assert!(every_rail_row.is_ascii(), "{every_rail_row:?}");
}

#[test]
fn compact_density_keeps_the_rails_on_single_lines() {
    let mut app = chat(true, false);
    app.set_viewport(80, 24);
    let frame = Frame::of(&app, 80, 24);
    let you = frame.row_with("You  12:00");
    assert!(
        frame.lines[you].contains(PROMPT),
        "{}",
        frame.lines.join("\n")
    );
    let rail = frame.col_of(you, '┃');
    assert_eq!(frame.ch(rail + 2, you), '›');
    assert_eq!(frame.style(rail, you).fg, Role::Primary);
    let reply = frame.row_with("Found three");
    assert_eq!(frame.ch(rail, reply), '│');
    assert_eq!(frame.style(rail, reply).fg, Role::Tertiary);
    assert_eq!(reply, you + 1, "compact messages are one line each");
}

#[test]
fn a_focused_message_shows_it_with_a_focus_rail_over_the_selection_fill() {
    let mut app = chat(true, false);
    let unfocused = Frame::of(&app, 120, 40);
    let rail = unfocused.col_of(unfocused.row_with("You  12:00"), '┃');
    app.focus = hutch_tui::app::Focus::Stream;
    app.stream_focus = Some(0);
    let frame = Frame::of(&app, 120, 40);
    let header = frame.row_with("You  12:00");
    assert_eq!(frame.ch(rail, header), '┃', "still your rail when focused");
    assert_eq!(frame.style(rail, header).fg, Role::Focus);
    assert_eq!(
        frame.style(rail, header).bg,
        Role::Panel,
        "Focus on Panel clears 3 : 1 in every theme; Focus on Selection does not in Nord"
    );
    assert_eq!(frame.style(rail + 20, header).bg, Role::Selection);
    // The bot's reply is not focused, so it keeps its thin grey rail.
    let reply = frame.row_with("Hutch  bot");
    assert_eq!(frame.style(rail, reply).fg, Role::Tertiary);
}

/// A railed block has no border, so it needs two rows fewer of scrolling than
/// a boxed one. Down on a focused message must either scroll it or move on to
/// the next block, never do nothing, whatever its length.
#[test]
fn down_on_a_focused_message_always_does_something_at_any_length() {
    use crossterm::event::KeyCode;
    for lines in 1..=45 {
        let mut app = base_app();
        let prompt = (1..=lines)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let events = vec![chunk_record(3, REPLY)];
        let run = run_summary("run-1", "completed", true, &prompt);
        set_chat_run(&mut app, detail(run, events), Vec::new());
        app.screen = Screen::Chat;
        app.focus = hutch_tui::app::Focus::Stream;
        app.stream_focus = Some(0);
        let message_rows = |app: &App| -> String {
            // Only the message's own text rows: the status line shows the
            // scroll position and changes even when nothing on screen moves.
            text(&ui::render(app, 120, 40))
                .lines()
                .filter(|row| row.contains("line "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let before = message_rows(&app);
        press(&mut app, KeyCode::Down);
        let after = message_rows(&app);
        assert!(
            app.stream_focus != Some(0) || before != after,
            "Down did nothing with a {lines}-line message"
        );
    }
}

#[test]
fn a_focused_one_line_message_turns_bold_as_it_did_before() {
    let mut app = chat(true, false);
    app.set_viewport(80, 24);
    let unfocused = Frame::of(&app, 80, 24);
    let row = unfocused.row_with("You  12:00");
    let rail = unfocused.col_of(row, '┃');
    let at = unfocused.lines[row].find("Clean").expect("text");
    let col = unfocused.lines[row][..at].chars().count();
    assert!(
        !unfocused.style(col, row).bold,
        "unfocused text is regular weight"
    );
    app.focus = hutch_tui::app::Focus::Stream;
    app.stream_focus = Some(0);
    let focused = Frame::of(&app, 80, 24);
    assert!(focused.style(col, row).bold, "focused compact text is bold");
    assert_eq!(focused.style(rail, row).fg, Role::Focus);
}
