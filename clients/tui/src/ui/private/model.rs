use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, wrap_text};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::work::private::{PRIVATE_DISCLAIMER, PrivateModelView};

pub(super) fn draw_model_state(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    max_height: usize,
) -> usize {
    if max_height == 0 {
        return 0;
    }
    let active = app.private.run.is_some() || app.private.sending;
    let lines = model_lines(app, width, active);
    let panel = !active;
    let desired = if panel { lines.len() + 2 } else { lines.len() };
    let height = desired.min(max_height).max(1);
    if panel && height >= 3 {
        let border = if app
            .private
            .model
            .as_ref()
            .is_some_and(|model| model.is_cloud())
        {
            Role::Warning
        } else {
            Role::Tertiary
        };
        crate::ui::components::draw_panel(
            buffer,
            x,
            y,
            width,
            height,
            crate::ui::components::PanelStyle::new(Role::Panel, border, app.unicode, false),
        );
        draw_lines(
            buffer,
            x + 2,
            y + 1,
            width.saturating_sub(4),
            &lines,
            height - 2,
        );
        return height;
    }
    draw_lines(buffer, x, y, width, &lines, height);
    height
}

pub(super) fn state_height(app: &App, width: usize, max_height: usize) -> usize {
    if max_height == 0 {
        return 0;
    }
    let active = app.private.run.is_some() || app.private.sending;
    let lines = model_lines(app, width, active);
    let desired = if active { lines.len() } else { lines.len() + 2 };
    desired.min(max_height).max(1)
}

fn draw_lines(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    lines: &[Line],
    limit: usize,
) {
    for (index, line) in lines.iter().take(limit).enumerate() {
        draw_line(buffer, x, y + index, &fit_line(line, width), width);
    }
}

fn model_lines(app: &App, width: usize, active: bool) -> Vec<Line> {
    if app.private.loading_model {
        return wrapped_lines(
            "Private model state · reading GET /v1/private/model…",
            Role::Secondary,
            width,
        );
    }
    if let Some(error) = &app.private.model_error {
        let mut lines = wrapped_lines(
            &format!("Private model state unavailable: {error}"),
            Role::Warning,
            width,
        );
        lines.extend(wrapped_lines(
            "Sending is blocked until the daemon's private model state resolves.",
            Role::Secondary,
            width,
        ));
        return lines;
    }
    match &app.private.model {
        Some(model) => ready_lines(model, width, active),
        None => wrapped_lines(
            "Private model state has not been read yet.",
            Role::Secondary,
            width,
        ),
    }
}

fn ready_lines(model: &PrivateModelView, width: usize, active: bool) -> Vec<Line> {
    let head_role = if model.is_cloud() {
        Role::Warning
    } else {
        Role::Success
    };
    if active {
        let privacy = if model.local {
            "local".to_string()
        } else {
            format!("cloud · not private from {}", model.provider_name)
        };
        return wrapped_lines(
            &format!(
                "model {} · {} · {privacy}",
                model.model, model.provider_name
            ),
            head_role,
            width,
        );
    }
    let mut lines = wrapped_lines(
        &format!(
            "model {} · provider {} · {}",
            model.model,
            model.provider_name,
            if model.local { "local" } else { "cloud" }
        ),
        head_role,
        width,
    );
    if model.is_cloud() {
        lines.extend(wrapped_lines(
            &format!("not private from {}", model.provider_name),
            Role::Warning,
            width,
        ));
    }
    if let Some(warning) = &model.warning {
        lines.extend(wrap_text(
            warning,
            width.max(1),
            Style::new().fg(Role::Warning).bold(),
        ));
    }
    if model.local && !model.local_option.trim().is_empty() {
        lines.extend(wrapped_lines(&model.local_option, Role::Secondary, width));
    }
    lines.extend(wrapped_lines(PRIVATE_DISCLAIMER, Role::Secondary, width));
    lines.extend(wrapped_lines(
        "ctrl+m chooses the provider and model for this private chat.",
        Role::Tertiary,
        width,
    ));
    lines
}

fn wrapped_lines(text: &str, role: Role, width: usize) -> Vec<Line> {
    wrap_text(text, width.max(1), Style::new().fg(role))
}
