use crate::app::{App, Focus};
use crate::cell::{
    CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_spans, wrap_text,
};
use crate::glyphs::{action_for, run_glyph, tool_glyph, tool_word};
use crate::theme::Role;
use crate::transcript::{Item, ItemKind, ToolState, ToolView};
use crate::ui::approval::{approval_lines, batch_lines};

pub fn render_transcript(
    buffer: &mut CellBuffer,
    app: &App,
    items: &[Item],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if width < 4 || height == 0 {
        return;
    }
    if items.is_empty() {
        let line = Line::new();
        let _ = line;
        render_empty(buffer, app, x, y, width);
        return;
    }
    let focus = if app.focus == Focus::Stream {
        app.stream_focus
    } else {
        None
    };
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or("completed");
    let terminal = crate::transcript::is_terminal_state(state);
    let blocks: Vec<Block> = items
        .iter()
        .enumerate()
        .map(|(index, item)| build_block(app, item, index, width, terminal))
        .collect();
    let chosen = visible_indices(&blocks, height, focus);
    let mut cursor = y;
    for index in chosen {
        let block = &blocks[index];
        if cursor + block.height > y + height {
            break;
        }
        draw_block(buffer, app, block, focus == Some(index), x, cursor, width);
        cursor += block.height;
    }
}

fn visible_indices(blocks: &[Block], height: usize, focus: Option<usize>) -> Vec<usize> {
    let mut chosen = Vec::new();
    let mut used = 0usize;
    for (index, block) in blocks.iter().enumerate().rev() {
        if used + block.height > height {
            if focus == Some(index) {
                chosen.clear();
                chosen.push(index);
            }
            break;
        }
        used += block.height;
        chosen.push(index);
    }
    if let Some(selected) = focus
        && !chosen.contains(&selected)
    {
        chosen.clear();
        let mut top = height;
        for (index, block) in blocks.iter().enumerate().skip(selected) {
            if block.height > top {
                break;
            }
            top = top.saturating_sub(block.height);
            chosen.push(index);
        }
    }
    chosen.sort_unstable();
    chosen
}

fn render_empty(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "No runs yet in the main chat. Type a message below and send it.",
        Style::new().fg(Role::Secondary),
    );
    let lines = wrap_spans(&line, width);
    for (index, line) in lines.iter().take(2).enumerate() {
        draw_line(buffer, x, y + index, line, width);
    }
    let _ = app;
}

struct Block {
    content: Vec<Line>,
    height: usize,
    bg: Role,
    border: Role,
}

fn build_block(app: &App, item: &Item, index: usize, width: usize, terminal: bool) -> Block {
    let collapsed = app.collapsed.contains(&index);
    let inner_width = width.saturating_sub(4).max(2);
    let (mut content, bg, border) = match &item.kind {
        ItemKind::User(text) => {
            let mut lines = header_line(app, "You", None, item.time.as_deref(), Role::Text);
            let body = wrap_text(text, inner_width, Style::new().fg(Role::Text));
            lines.extend(body);
            (lines, Role::Raised, Role::Tertiary)
        }
        ItemKind::Assistant(text) => {
            assistant_block(app, text, item.time.as_deref(), inner_width, terminal)
        }
        ItemKind::Tool(tool) => {
            let lines = tool_lines(app, tool, inner_width);
            (lines, Role::Panel, Role::Tertiary)
        }
        ItemKind::System(kind) => {
            let mut lines = Line::new();
            push_span(
                &mut lines,
                format!("! {}: ", kind.key()),
                Style::new().fg(Role::Warning).bold(),
            );
            push_span(
                &mut lines,
                kind.text().to_string(),
                Style::new().fg(Role::Secondary),
            );
            let wrapped = wrap_spans(&lines, inner_width);
            (wrapped, Role::Panel, Role::Warning)
        }
        ItemKind::Approval(id) => {
            let (lines, border) = approval_lines(app, id, inner_width);
            (lines, Role::Panel, border)
        }
        ItemKind::Batch(ids) => {
            let lines = batch_lines(app, ids, inner_width);
            (lines, Role::Panel, Role::Warning)
        }
    };
    let preserve = matches!(item.kind, ItemKind::Approval(_) | ItemKind::Batch(_));
    if !preserve {
        trim_block(&mut content, collapsed);
    }
    let height = content.len() + 2;
    Block {
        content,
        height,
        bg,
        border,
    }
}

fn header_line(
    app: &App,
    name: &str,
    glyph: Option<(&str, Role)>,
    time: Option<&str>,
    _name_color: Role,
) -> Vec<Line> {
    let mut line = Line::new();
    if let Some((glyph, role)) = glyph {
        push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    }
    push_span(&mut line, name, Style::new().fg(Role::Text).bold());
    if let Some(time) = time {
        push_span(
            &mut line,
            format!("  {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    let _ = app;
    vec![line]
}

fn assistant_block(
    app: &App,
    text: &str,
    time: Option<&str>,
    inner_width: usize,
    terminal: bool,
) -> (Vec<Line>, Role, Role) {
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or("completed");
    let glyph = if terminal {
        run_glyph(state, app.unicode).to_string()
    } else {
        run_glyph("running", app.unicode).to_string()
    };
    let role = if terminal {
        Role::Secondary
    } else {
        Role::Primary
    };
    let mut lines = header_line(app, &app.bot_name(), Some((&glyph, role)), time, Role::Text);
    let mut body = wrap_text(text, inner_width, Style::new().fg(Role::Text));
    if !terminal && let Some(last) = body.last_mut() {
        push_span(last, "\u{258c}", Style::new().fg(Role::Primary).bold());
    }
    if body.is_empty() {
        body.push(Line::new());
    }
    lines.extend(body);
    (lines, Role::Panel, Role::Tertiary)
}

fn trim_block(content: &mut Vec<Line>, collapsed: bool) {
    if collapsed && content.len() > 1 {
        content.truncate(1);
        if let Some(line) = content.last_mut() {
            push_span(
                line,
                " \u{2026} collapsed",
                Style::new().fg(Role::Secondary),
            );
        }
    }
    if content.len() > 6 {
        content.truncate(6);
        if let Some(line) = content.last_mut() {
            push_span(line, " \u{2026}", Style::new().fg(Role::Secondary));
        }
    }
}
fn tool_lines(app: &App, tool: &ToolView, inner_width: usize) -> Vec<Line> {
    let state_key = tool.status.key();
    let state_role = match tool.status {
        ToolState::Parked => Role::Warning,
        ToolState::Done => Role::Success,
        ToolState::Failed | ToolState::Denied => Role::Error,
        ToolState::Running | ToolState::Proposed => Role::Primary,
    };
    let state_glyph = tool_glyph(state_key, app.unicode);
    let action = action_for(&tool.name);
    let action_text = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("{state_glyph} "),
        Style::new().fg(state_role).bold(),
    );
    push_span(
        &mut header,
        format!("{action_text} "),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut header,
        tool.name.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    let state_text = tool_word(state_key);
    let right_width = state_text.chars().count();
    let left_width = line_width(&header);
    let mut full = header;
    if left_width + 2 + right_width <= inner_width {
        let spaces = inner_width - left_width - right_width;
        push_span(&mut full, " ".repeat(spaces), Style::new());
        push_span(
            &mut full,
            state_text.to_string(),
            Style::new().fg(state_role),
        );
    } else {
        full = crate::ui::components::fit_line(&full, inner_width);
    }
    let mut lines = vec![full];
    let summary = tool_summary(tool);
    if !summary.is_empty() {
        let wrapped = wrap_text(&summary, inner_width, Style::new().fg(Role::Secondary));
        lines.extend(wrapped.into_iter().take(4));
    }
    lines
}

fn tool_summary(tool: &ToolView) -> String {
    if !tool.output.trim().is_empty() {
        tool.output.trim().to_string()
    } else if let Some(approval) = &tool.approval {
        approval.clone()
    } else if !tool.command.trim().is_empty() {
        tool.command.trim().to_string()
    } else {
        String::new()
    }
}

fn draw_block(
    buffer: &mut CellBuffer,
    app: &App,
    block: &Block,
    focused: bool,
    x: usize,
    y: usize,
    width: usize,
) {
    let border = if focused { Role::Focus } else { block.border };
    crate::ui::components::draw_panel(
        buffer,
        x,
        y,
        width,
        block.height,
        crate::ui::components::PanelStyle::new(block.bg, border, app.unicode, focused),
    );
    let inner_width = width.saturating_sub(4);
    for (index, line) in block.content.iter().enumerate() {
        draw_line(buffer, x + 2, y + 1 + index, line, inner_width);
    }
}
