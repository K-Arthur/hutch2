use crate::app::{App, SetupMode};
use crate::cell::{Line, Style, push_span, wrap_spans};
use crate::theme::Role;

pub(super) fn build_steps(app: &App, max_w: usize, compact: bool) -> Vec<Line> {
    let mut lines = step_one(app, max_w);
    lines.extend(step_two(app, max_w, compact));
    lines.extend(step_three(app, max_w));
    lines.extend(step_four(app, max_w));
    lines
}

fn step_one(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut first = Line::new();
    if app.channel_connected {
        push_span(
            &mut first,
            "\u{2713} ",
            Style::new().fg(Role::Success).bold(),
        );
        push_span(
            &mut first,
            "1 \u{00b7} Daemon found on this machine (127.0.0.1)",
            Style::new().fg(Role::Text),
        );
    } else {
        push_span(&mut first, "\u{2715} ", Style::new().fg(Role::Error).bold());
        push_span(
            &mut first,
            "1 \u{00b7} Daemon not found on this machine (127.0.0.1)",
            Style::new().fg(Role::Text),
        );
    }
    lines.extend(wrap_spans(&first, max_w));
    if app.channel_connected
        && let Some(status) = &app.status
        && !status.is_running()
    {
        let text = if status.needs_start() {
            format!("    {} \u{2014} press s to start", status.word)
        } else {
            format!("    daemon state: {}", status.word)
        };
        push_wrapped(&mut lines, &text, Style::new().fg(Role::Secondary), max_w);
    }
    if let Some(error) = &app.setup_error {
        push_wrapped(
            &mut lines,
            &format!("    setup state unavailable: {error}"),
            Style::new().fg(Role::Error),
            max_w,
        );
    }
    lines
}

fn step_two(app: &App, max_w: usize, compact: bool) -> Vec<Line> {
    let connected = app.provider_connected();
    let mut lines = step_header(connected, "2 \u{00b7} Connect a model", max_w);
    if connected {
        lines.extend(connected_lines(app, max_w));
        return lines;
    }
    match app.setup_mode {
        SetupMode::ProviderKey => lines.extend(provider_key_lines(app, max_w)),
        SetupMode::Local => lines.extend(local_lines(app, max_w, compact)),
        SetupMode::Idle | SetupMode::Workspace => lines.extend(option_lines(app, max_w)),
    }
    lines
}

fn step_header(checked: bool, text: &str, max_w: usize) -> Vec<Line> {
    let mut step = Line::new();
    push_span(
        &mut step,
        if checked { "\u{2713} " } else { "\u{25cf} " },
        Style::new()
            .fg(if checked {
                Role::Success
            } else {
                Role::Primary
            })
            .bold(),
    );
    push_span(&mut step, text.to_string(), Style::new().fg(Role::Text));
    wrap_spans(&step, max_w)
}

fn connected_lines(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let text = if app.setup.is_none() {
        format!(
            "    configured: {} / {} (from the channel; not verified here)",
            app.provider_label(),
            app.model_label()
        )
    } else {
        let provider = app
            .setup
            .as_ref()
            .and_then(|setup| setup.provider.provider.clone())
            .unwrap_or_else(|| app.provider_label());
        let model = app
            .setup
            .as_ref()
            .and_then(|setup| setup.provider.model.clone())
            .unwrap_or_else(|| app.model_label());
        let local = app.setup.as_ref().is_some_and(|setup| setup.provider.local);
        let suffix = if local { " (local, private)" } else { "" };
        format!("    connected: {provider} / {model}{suffix}")
    };
    push_wrapped(&mut lines, &text, Style::new().fg(Role::Secondary), max_w);
    lines
}

fn provider_key_lines(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let (id, name) = app.setup_provider();
    push_wrapped(
        &mut lines,
        &format!("    provider: {name} ({id}) \u{00b7} tab changes it"),
        Style::new().fg(Role::Secondary),
        max_w,
    );
    let value = if app.setup_input.is_empty() {
        "paste the key".to_string()
    } else {
        app.masked_setup_input()
    };
    push_wrapped(
        &mut lines,
        &format!("    > {value}"),
        Style::new().fg(Role::Text),
        max_w,
    );
    push_wrapped(
        &mut lines,
        "    enter connects \u{00b7} esc cancels",
        Style::new().fg(Role::Secondary),
        max_w,
    );
    lines
}

fn local_lines(app: &App, max_w: usize, compact: bool) -> Vec<Line> {
    let mut lines = Vec::new();
    let (_, name) = app.setup_local();
    push_wrapped(
        &mut lines,
        &format!(
            "    local: {name} \u{00b7} enter scans \u{00b7} tab switches \u{00b7} esc cancels"
        ),
        Style::new().fg(Role::Secondary),
        max_w,
    );
    let limit = if compact { 3 } else { 6 };
    if app.setup_local_models.is_empty() {
        push_wrapped(
            &mut lines,
            "    no models listed yet",
            Style::new().fg(Role::Secondary),
            max_w,
        );
        return lines;
    }
    for (index, model) in app.setup_local_models.iter().take(limit).enumerate() {
        let context = model
            .context_length
            .map(|length| format!(" \u{00b7} {length} ctx"))
            .unwrap_or_default();
        push_wrapped(
            &mut lines,
            &format!("    {}  {}{context}", index + 1, model.id),
            Style::new().fg(Role::Secondary),
            max_w,
        );
    }
    push_wrapped(
        &mut lines,
        "    press a number to connect",
        Style::new().fg(Role::Secondary),
        max_w,
    );
    lines
}

fn option_lines(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for option in [
        "    a  paste a provider key (fourteen providers, OpenCode Go and Command Code included)",
        "    b  sign in with OpenCode Go or Command Code plan key",
        "    c  use a local model (Ollama or LM Studio)",
    ] {
        push_wrapped(&mut lines, option, Style::new().fg(Role::Secondary), max_w);
    }
    if app.is_configured() {
        let text = format!(
            "    configured: {} / {} (from the channel; not verified here)",
            app.provider_label(),
            app.model_label()
        );
        push_wrapped(&mut lines, &text, Style::new().fg(Role::Secondary), max_w);
    }
    lines
}

fn step_three(app: &App, max_w: usize) -> Vec<Line> {
    let set = app.workspace_set();
    let mut lines = Vec::new();
    let mut step = Line::new();
    push_span(
        &mut step,
        if set { "\u{2713} " } else { "\u{25cb} " },
        Style::new()
            .fg(if set { Role::Success } else { Role::Secondary })
            .bold(),
    );
    push_span(
        &mut step,
        "3 \u{00b7} Choose the workspace folder",
        Style::new().fg(Role::Text),
    );
    lines.extend(wrap_spans(&step, max_w));
    if set {
        lines.extend(workspace_set_lines(app, max_w));
    } else if app.setup_mode == SetupMode::Workspace {
        lines.extend(workspace_input_lines(app, max_w));
    } else {
        push_wrapped(
            &mut lines,
            "    press w to type a folder path",
            Style::new().fg(Role::Secondary),
            max_w,
        );
    }
    lines
}

fn workspace_set_lines(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let path = app
        .setup
        .as_ref()
        .and_then(|setup| setup.workspace.path.clone())
        .or_else(|| app.main_bot.as_ref().and_then(|bot| bot.workspace.clone()))
        .unwrap_or_else(|| "set".to_string());
    push_wrapped(
        &mut lines,
        &format!("    workspace: {path}"),
        Style::new().fg(Role::Secondary),
        max_w,
    );
    lines
}

fn workspace_input_lines(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let value = if app.setup_input.is_empty() {
        "type an existing absolute path"
    } else {
        app.setup_input.as_str()
    };
    push_wrapped(
        &mut lines,
        &format!("    > {value}"),
        Style::new().fg(Role::Text),
        max_w,
    );
    push_wrapped(
        &mut lines,
        "    enter saves \u{00b7} esc cancels",
        Style::new().fg(Role::Secondary),
        max_w,
    );
    if let Some(default) = app
        .setup
        .as_ref()
        .and_then(|setup| setup.default_workspace.path.clone())
    {
        push_wrapped(
            &mut lines,
            &format!("    default: {default}"),
            Style::new().fg(Role::Secondary),
            max_w,
        );
    }
    lines
}

fn step_four(app: &App, max_w: usize) -> Vec<Line> {
    let configured = app.can_rename_bot();
    let ready = app.can_create_bot();
    let mut lines = Vec::new();
    let mut step = Line::new();
    push_span(
        &mut step,
        if configured {
            "\u{2713} "
        } else if ready {
            "\u{25cf} "
        } else {
            "\u{25cb} "
        },
        Style::new()
            .fg(if configured {
                Role::Success
            } else if ready {
                Role::Primary
            } else {
                Role::Secondary
            })
            .bold(),
    );
    push_span(
        &mut step,
        "4 \u{00b7} Name your main assistant",
        Style::new().fg(Role::Text),
    );
    lines.extend(wrap_spans(&step, max_w));
    let text = if configured {
        format!("    current: {}", app.bot_name())
    } else if ready {
        "    type a name below and press enter to create".to_string()
    } else {
        format!("    waiting: {}", app.setup_missing_text())
    };
    push_wrapped(&mut lines, &text, Style::new().fg(Role::Secondary), max_w);
    lines
}

fn push_wrapped(lines: &mut Vec<Line>, text: &str, style: Style, max_w: usize) {
    let mut line = Line::new();
    push_span(&mut line, text.to_string(), style);
    lines.extend(wrap_spans(&line, max_w));
}

pub(super) fn waiting_text(app: &App) -> String {
    format!("waiting: {}", app.setup_missing_text())
}
