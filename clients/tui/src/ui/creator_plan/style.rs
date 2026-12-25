//! Pane 6: the creator style and hard-no rules.

use crate::app::App;
use crate::cell::CellBuffer;
use crate::theme::Role;

use super::{Row, draw_rows, empty_rows, marker, panel};

pub(in crate::ui) fn draw_style_pane(
    buffer: &mut CellBuffer,
    app: &App,
    area: (usize, usize, usize, usize),
) {
    let (_, _, _, h) = area;
    if h < 3 {
        return;
    }
    panel(buffer, app, area);
    let view = &app.work.creator.plan;
    let mut rows = Vec::new();
    match &view.style {
        Some(style) => {
            let state = if style.confirmed { "confirmed" } else { "not confirmed" };
            rows.push(Row::new().put("Style ", Role::Text, true).dim(format!(
                "{} · v{} · {state} · {} reference videos",
                style.name, style.version, style.references
            )));
            rows.push(Row::new().dim("Hard no: Studio checks every plan against these. A rule that blocks stops approval."));
            for (i, rule) in style.rules.iter().enumerate() {
                let on = i == view.rule_selected;
                let (word, role) = if rule.severity == "warn" { ("warns ", Role::Warning) } else { ("blocks", Role::Error) };
                rows.push(
                    Row::new()
                        .put(marker(on), Role::Primary, true)
                        .put(word, role, true)
                        .text(format!("  {}  ", rule.label))
                        .dim(rule.rule.clone())
                        .selected(on),
                );
            }
            if style.rules.is_empty() {
                rows.push(Row::new().dim("No hard-no rules yet."));
            }
        }
        None => rows.extend(empty_rows(app, "No style saved yet. Studio uses its defaults. /hardno add <rule> saves your first one.")),
    }
    rows.push(Row::new());
    rows.push(
        Row::new().dim("/hardno add <rule> [warn] · /hardno remove <rule> · s severity · x remove"),
    );
    rows.push(
        Row::new().dim("Rules: ").text(
            crate::work::creator_style::HARD_NO_CATALOG
                .map(|(r, _, _)| r.trim_start_matches("no_"))
                .join(", "),
        ),
    );
    rows.push(
        Row::new().dim(
            "Test at 480p first and renders at once are set in Desktop, Settings, Video editor.",
        ),
    );
    draw_rows(buffer, area, &rows);
}
