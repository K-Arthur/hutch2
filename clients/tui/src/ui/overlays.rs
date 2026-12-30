use crate::app::{App, Overlay};
use crate::cell::CellBuffer;
use crate::ui::{
    computer, feed_editor, handoff, help, navigation_overlays, palette, pickers, provider_key,
    search, spend, switcher, t5_overlays,
};

mod panels;
mod routine_edit;

pub(crate) use panels::draw_scroll_panel;

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if render_surface_overlay(buffer, app, width, height) {
        return;
    }
    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => help::render(buffer, app, width, height),
        Overlay::Palette { filter, selected } => {
            palette::render(buffer, app, width, height, filter, *selected)
        }
        Overlay::Switcher { filter, selected } => {
            switcher::render(buffer, app, width, height, filter, *selected)
        }
        Overlay::NewChat { selected } => {
            navigation_overlays::render_new_chat(buffer, app, width, height, *selected)
        }
        Overlay::Actions { selected } => {
            navigation_overlays::render_actions(buffer, app, width, height, *selected)
        }
        Overlay::Spend { scroll, form } => {
            spend::render(buffer, app, width, height, *scroll, form.as_ref())
        }
        Overlay::GoTo { selected } => {
            navigation_overlays::render_go_to(buffer, app, width, height, *selected)
        }
        Overlay::HandoffItems { chat_id, scroll } => {
            handoff::render_items_overlay(buffer, app, width, height, chat_id, *scroll)
        }
        Overlay::Memory { index, scroll } => {
            search::render_memory_overlay(buffer, app, width, height, *index, *scroll)
        }
        _ => render_detail_overlay(buffer, app, width, height),
    }
}

fn render_surface_overlay(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) -> bool {
    match &app.overlay {
        Overlay::FeedEditor {
            content,
            label,
            cursor,
            field,
            version_selected,
            error,
        } => feed_editor::render(
            buffer,
            app,
            width,
            height,
            content,
            label,
            *cursor,
            *field,
            *version_selected,
            error.as_deref(),
        ),
        Overlay::ProviderKey {
            provider,
            input,
            error,
        } => provider_key::render(
            buffer,
            app,
            width,
            height,
            provider,
            input,
            error.as_deref(),
        ),
        Overlay::PrivateModelPicker { filter, selected } => {
            pickers::render_private_model_picker(buffer, app, width, height, filter, *selected)
        }
        Overlay::Engine { selected } => {
            crate::ui::engine::render(buffer, app, width, height, *selected)
        }
        Overlay::ComputerSite {
            agent,
            value,
            include_subdomains,
            error,
        } => computer::render_site_overlay(
            buffer,
            app,
            width,
            height,
            agent,
            value,
            *include_subdomains,
            error.as_deref(),
        ),
        _ => return false,
    }
    true
}

fn render_detail_overlay(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    match &app.overlay {
        Overlay::Record {
            approval_id,
            scroll,
        } => panels::record(buffer, app, width, height, approval_id, *scroll),
        Overlay::RuleEdit(edit) => panels::rule_edit(buffer, app, width, height, edit),
        Overlay::RoutineEdit(edit) => routine_edit::render(buffer, app, width, height, edit),
        Overlay::RunRecord { run_id, scroll } => {
            panels::run_record(buffer, app, width, height, run_id, *scroll)
        }
        Overlay::Receipt {
            run_id,
            receipt_id,
            scroll,
        } => panels::receipt(buffer, app, width, height, run_id, receipt_id, *scroll),
        Overlay::FullDiff { run_id, scroll } => {
            panels::full_diff(buffer, app, width, height, run_id, *scroll)
        }
        Overlay::Source {
            title,
            lines,
            scroll,
        } => t5_overlays::render_source(buffer, app, width, height, title, lines, *scroll),
        Overlay::Deliverable { index, scroll } => {
            t5_overlays::render_deliverable(buffer, app, width, height, *index, *scroll)
        }
        _ => render_picker_overlay(buffer, app, width, height),
    }
}

fn render_picker_overlay(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    match &app.overlay {
        Overlay::ModelPicker {
            filter,
            selected,
            for_next_run,
        } => pickers::render_model_picker(
            buffer,
            app,
            width,
            height,
            filter,
            *selected,
            *for_next_run,
        ),
        Overlay::PostureSwitcher { selected } => {
            pickers::render_posture_switcher(buffer, app, width, height, *selected)
        }
        Overlay::NewBot {
            name,
            role,
            face_index,
            field,
            error,
        } => pickers::render_new_bot(
            buffer,
            app,
            width,
            height,
            name,
            role,
            *face_index,
            *field,
            error.as_deref(),
        ),
        _ => {}
    }
}
