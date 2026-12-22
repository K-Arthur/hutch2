use crate::app::App;
use crate::cell::{Line, Style, line_width, push_span, wrap_text};
use crate::glyphs::{action_for, tool_glyph, tool_word};
use crate::theme::Role;
use crate::transcript::{ToolState, ToolView};
use crate::ui::components::fit_line;

pub(super) fn tool_lines(app: &App, tool: &ToolView, inner_width: usize) -> Vec<Line> {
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
    if left_width + 2 + right_width <= inner_width {
        let spaces = inner_width - left_width - right_width;
        push_span(&mut header, " ".repeat(spaces), Style::new());
        push_span(
            &mut header,
            state_text.to_string(),
            Style::new().fg(state_role),
        );
    } else {
        header = fit_line(&header, inner_width);
    }
    let mut lines = vec![header];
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
