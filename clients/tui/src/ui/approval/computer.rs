//! Terminal screen 64: a computer approval in words only. The terminal never
//! draws the picture; `v` opens the redacted image in the system viewer.

use std::path::Path;

use crate::app::App;
use crate::cell::{Line, Style, push_span};
use crate::theme::Role;
use crate::ui::approval::{approval_header, cost_and_trace, outcome_line};
use crate::ui::text::chips_line;
use crate::work::inbox::ApprovalCard;

fn class_words(class: &str) -> &'static str {
    match class {
        "send" => "sends as you",
        "pay" => "pays · you finish this",
        "sign" => "signs",
        "delete" => "deletes",
        "read" => "reads the page",
        "execute" => "runs",
        _ => "changes something",
    }
}

fn sentence_without_scheme(url: &str) -> String {
    url.trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .to_string()
}

fn field(lines: &mut Vec<Line>, label: &str, value: String, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{label:<10}"),
        Style::new().fg(Role::Secondary),
    );
    push_span(&mut line, value, Style::new().fg(Role::Text));
    lines.extend(crate::cell::wrap_spans(&line, width));
}

/// The two-line target phrase and the page line, then class and intent.
fn detail(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    let approval = &card.approval;
    let Some(computer) = &approval.computer else {
        return;
    };
    let role = computer.target.role.trim();
    let name = computer.target.name.trim();
    let element = match (role.is_empty(), name.is_empty()) {
        (false, false) => format!("{role} · \u{201c}{name}\u{201d}"),
        (false, true) => role.to_string(),
        (true, false) => format!("\u{201c}{name}\u{201d}"),
        (true, true) => "the page".to_string(),
    };
    field(lines, "element", element, width);
    let page = if computer.target.url.trim().is_empty() {
        approval.target.value.clone()
    } else {
        computer.target.url.clone()
    };
    field(lines, "page", sentence_without_scheme(&page), width);
    let klass = if computer.class.trim().is_empty() {
        approval.action.class.as_str()
    } else {
        computer.class.as_str()
    };
    field(
        lines,
        "class",
        format!("{} · Hutch browser, level 0", class_words(klass)),
        width,
    );
    if !computer.intent.trim().is_empty() {
        field(
            lines,
            "asked",
            format!("\u{201c}{}\u{201d}", computer.intent.trim()),
            width,
        );
    }
}

fn refusal(lines: &mut Vec<Line>, class: &str, width: usize) {
    if !matches!(class, "pay" | "sign" | "delete") {
        return;
    }
    crate::ui::text::push_wrapped(
        lines,
        "paying is never allowed for an agent, even with a rule. Taking over is not in this version; stop here instead.",
        Style::new().fg(Role::Warning),
        width,
    );
}

fn hints(
    approval: &crate::work::approval::ApprovalView,
    now: i64,
) -> Vec<(&'static str, &'static str)> {
    let mut items: Vec<(&'static str, &'static str)> = Vec::new();
    if approval.is_decidable(now) {
        if approval.action.class == "send" {
            items.push(("a", "send once"));
        } else {
            items.push(("a", "allow once"));
        }
        if approval.allow_run_offered() {
            items.push(("s", "this site, this run"));
        }
        items.push(("d", "deny"));
    }
    if approval.screenshot_available() {
        items.push(("v", "open picture"));
    } else {
        items.push(("v", "view record"));
    }
    items.push(("esc", "later"));
    items
}

/// Renders one computer approval panel in words; nothing here draws pixels.
pub fn computer_lines(app: &App, card: &ApprovalCard, width: usize, now: i64) -> Vec<Line> {
    let approval = &card.approval;
    let pulse = approval.state == "pending" && app.approval_pulse(&approval.id);
    let mut lines = Vec::new();
    approval_header(&mut lines, app, card, width, now, pulse);
    crate::ui::text::push_wrapped(
        &mut lines,
        &approval.action_title(),
        Style::new().fg(Role::Text).bold(),
        width,
    );
    detail(&mut lines, card, width);
    refusal(&mut lines, &approval.action.class, width);
    if approval.screenshot_available() {
        crate::ui::text::push_wrapped(
            &mut lines,
            "v opens the redacted picture in your image viewer; the terminal itself never draws it.",
            Style::new().fg(Role::Secondary),
            width,
        );
    }
    cost_and_trace(&mut lines, card, width);
    outcome_line(&mut lines, card, width, now);
    let labels = hints(approval, now);
    if !labels.is_empty() {
        let mut flags = vec![false; labels.len()];
        if let Some(last) = flags.iter_mut().rev().nth(1) {
            *last = approval.is_decidable(now);
        }
        lines.push(chips_line(width, &labels, &flags));
    }
    lines
}

/// Writes a downloaded redacted picture for the system viewer. Only plain
/// ids become file names; a viewer is opened detached and never waited on.
pub fn picture_path(dir: &Path, approval_id: &str) -> Option<std::path::PathBuf> {
    let valid = !approval_id.is_empty()
        && approval_id.len() <= 128
        && approval_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    valid.then(|| dir.join(format!("{approval_id}.png")))
}

pub fn open_in_viewer(path: &Path) -> Result<(), String> {
    let (program, arg) = if cfg!(target_os = "macos") {
        ("open", path.as_os_str().to_string_lossy().to_string())
    } else if cfg!(target_os = "windows") {
        ("cmd", format!("/c start \"\" \"{}\"", path.display()))
    } else {
        ("xdg-open", path.as_os_str().to_string_lossy().to_string())
    };
    std::process::Command::new(program)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open {program}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{open_in_viewer, picture_path};

    #[test]
    fn picture_paths_are_plain_file_names_under_the_picture_dir() {
        let dir = std::path::Path::new("/tmp/hutch-tui-test");
        assert_eq!(
            picture_path(dir, "hutch-approval-1"),
            Some(dir.join("hutch-approval-1.png"))
        );
        for bad in ["", "../x", "a/b", "a b", "a?b"] {
            assert!(picture_path(dir, bad).is_none(), "{bad}");
        }
        let _ = open_in_viewer;
    }
}
