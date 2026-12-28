//! Screen 56: installed bot packages, with any newer version waiting, and
//! Screen 49: archived agents on the roster.
use crate::abc::model::Package;
use crate::app::App;
use crate::cell::{CellBuffer, Line};
use crate::theme::Role;
use crate::ui::abc_common::{Mark, bold, boxed, draw_lines, glyph, header, push_right, span};
use crate::ui::chrome::{reserve_footer, screen_frame};

const HINTS: [(&str, &str); 6] = [
    ("↑↓", "move"),
    ("i", "install from file"),
    ("u", "accept update"),
    ("e", "export"),
    ("x", "remove"),
    ("esc", "back"),
];

const ARCHIVED_HINTS: [(&str, &str); 4] = [
    ("↑↓", "move"),
    ("r", "restore"),
    ("v", "active agents"),
    ("esc", "back"),
];

fn note(buffer: &mut CellBuffer, x: usize, y: usize, w: usize, text: &str) {
    let mut line = Line::new();
    span(&mut line, text, Role::Secondary);
    draw_lines(buffer, x, y, w, &[line]);
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 24 || frame.height < 10 {
        return;
    }
    let bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let (x, w) = (frame.x + 2, frame.width.saturating_sub(4));
    let abc = &app.work.abc;
    let waiting = abc
        .packages
        .iter()
        .filter(|package| package.update_available.is_some())
        .count();
    let title = format!("Bot packages · {} installed", abc.packages.len());
    let right = format!("{waiting} update waiting for you");
    let sub = "Signed bundles of agents and one entry conversation. Installing never copies memory or keys.";
    let mut y = frame.y + header(buffer, app, (x, frame.y, w), &title, &right, sub) + 1;
    if let Some(error) = &abc.packages_error {
        note(
            buffer,
            x,
            y,
            w,
            &format!("The daemon refused the list: {error}"),
        );
    } else if abc.packages.is_empty() {
        note(
            buffer,
            x,
            y,
            w,
            "No packages yet. i installs one from a file; e exports your agents as one.",
        );
    }
    for (index, package) in abc.packages.iter().enumerate() {
        if y + 5 > bottom {
            break;
        }
        let selected = index == abc.package_selected;
        let lines = package_lines(app, package, selected, w.saturating_sub(4));
        let border = if selected {
            Role::Focus
        } else {
            Role::Tertiary
        };
        y += boxed(buffer, app, (x, y, w), &lines, border) + 1;
    }
}

fn package_lines(app: &App, package: &Package, selected: bool, width: usize) -> Vec<Line> {
    let abc = &app.work.abc;
    let mut top = Line::new();
    span(&mut top, if selected { "▸ " } else { "  " }, Role::Focus);
    bold(&mut top, package.name.clone(), Role::Text);
    span(
        &mut top,
        format!("  {} · {}", package.package_id, package.version),
        Role::Tertiary,
    );
    if let Some(version) = &package.update_available {
        let (g, role) = glyph(app, Mark::Waiting);
        let mut right = Line::new();
        span(&mut right, format!("{g} update {version} offered"), role);
        push_right(&mut top, &right, width);
    }
    let agents: Vec<String> = package
        .agent_ids
        .iter()
        .map(|id| abc.agent_label(id))
        .collect();
    let mut middle = Line::new();
    span(
        &mut middle,
        format!("    agents · {}", agents.join(" · ")),
        Role::Secondary,
    );
    let mut key = Line::new();
    let short: String = package.publisher_key.chars().take(12).collect();
    span(
        &mut key,
        format!("    publisher key · {short}…"),
        Role::Tertiary,
    );
    vec![top, middle, key]
}

/// The roster's archived view (Screen 49).
pub fn render_archived(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 24 || frame.height < 10 {
        return;
    }
    let bottom = reserve_footer(buffer, app, &frame, &ARCHIVED_HINTS, false);
    let (x, w) = (frame.x + 2, frame.width.saturating_sub(4));
    let abc = &app.work.abc;
    let title = format!("Archived agents · {}", abc.archived_agents.len());
    let sub = "Restoring an agent starts it again with the workspace, memory and history it had.";
    let mut y = frame.y
        + header(
            buffer,
            app,
            (x, frame.y, w),
            &title,
            "stopped · nothing deleted",
            sub,
        )
        + 1;
    if abc.archived_agents.is_empty() {
        note(buffer, x, y, w, "No archived agents.");
    }
    for (index, agent) in abc.archived_agents.iter().enumerate() {
        if y + 4 > bottom {
            break;
        }
        let selected = index == abc.archived_selected;
        let (g, role) = glyph(app, Mark::Idle);
        let mut top = Line::new();
        span(&mut top, if selected { "▸ " } else { "  " }, Role::Focus);
        bold(&mut top, agent.label().to_string(), Role::Secondary);
        span(&mut top, format!("  {g} archived"), role);
        let mut right = Line::new();
        span(&mut right, agent.origin.kind.clone(), Role::Tertiary);
        push_right(&mut top, &right, w.saturating_sub(4));
        let mut role_line = Line::new();
        span(
            &mut role_line,
            format!("    {}", agent.job_description),
            Role::Tertiary,
        );
        let border = if selected {
            Role::Focus
        } else {
            Role::Tertiary
        };
        y += boxed(buffer, app, (x, y, w), &[top, role_line], border) + 1;
    }
}
