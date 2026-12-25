use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::work::creator::{CreatorJob, CreatorQueueItem};

pub(super) fn draw_queue_pane(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) {
    if h < 4 {
        return;
    }
    let c = &app.work.creator;
    let mut filter_line = Line::new();
    let label = format!(
        "State [f]: {}   Platform [p]: {}",
        c.state_filter_name().replace('_', " "),
        c.platform_filter_name()
    );
    push_span(
        &mut filter_line,
        label,
        Style::new().fg(Role::Primary).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&filter_line, w), w);

    let list_h = h.saturating_sub(3).max(3);
    draw_panel(
        buffer,
        x,
        y + 1,
        w,
        list_h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    draw_queue_body(buffer, app, x, y + 1, w, list_h);
}

fn draw_queue_body(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    panel_y: usize,
    w: usize,
    list_h: usize,
) {
    let c = &app.work.creator;
    let inner_w = w.saturating_sub(4);
    let items = c.filtered_queue();
    if items.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No scheduled items match the current filter.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(
            buffer,
            x + 2,
            panel_y + 1,
            &fit_line(&line, inner_w),
            inner_w,
        );
        return;
    }
    let visible = list_h.saturating_sub(2);
    let start = (c.queue_selected + 1).saturating_sub(visible);
    for (offset, item) in items.iter().skip(start).take(visible).enumerate() {
        draw_queue_row(
            buffer,
            item,
            start + offset == c.queue_selected,
            x + 2,
            panel_y + 1 + offset,
            inner_w,
        );
    }
    if let Some(sel) = items.get(c.queue_selected) {
        draw_selected_detail(buffer, sel, x, panel_y + list_h, w);
    }
}

/// Two lines under the list: what is selected, then why it failed if it did.
fn draw_selected_detail(
    buffer: &mut CellBuffer,
    sel: &CreatorQueueItem,
    x: usize,
    y: usize,
    w: usize,
) {
    let mode = match sel.publish_mode.as_str() {
        "inbox" => " (inbox draft)",
        "direct" => " (direct post)",
        _ => "",
    };
    let mut line = Line::new();
    let text = format!(
        "Selected: {}{} · {} · approval={} · {}",
        sel.platform, mode, sel.title, sel.approval_state, sel.media_path
    );
    push_span(&mut line, text, Style::new().fg(Role::Warning));
    draw_line(buffer, x, y, &fit_line(&line, w), w);
    if !sel.failure.is_empty() {
        let mut why = Line::new();
        push_span(
            &mut why,
            format!("Why: {}", sel.failure),
            Style::new().fg(Role::Error),
        );
        draw_line(buffer, x, y + 1, &fit_line(&why, w), w);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_job_rows(
    buffer: &mut CellBuffer,
    app: &App,
    job: &CreatorJob,
    selected: bool,
    x: usize,
    y: usize,
    w: usize,
    bar_w: usize,
) {
    let state_fg = job_state_role(&job.state);
    draw_job_title(buffer, job, selected, state_fg, x, y, w);
    draw_job_progress(buffer, app, job, state_fg, x, y + 1, w, bar_w);
}

fn job_state_role(state: &str) -> Role {
    match state {
        "completed" => Role::Success,
        "failed" => Role::Error,
        "cancelled" => Role::Warning,
        "rendering" | "probing" => Role::Primary,
        _ => Role::Secondary,
    }
}

fn draw_job_title(
    buffer: &mut CellBuffer,
    job: &CreatorJob,
    selected: bool,
    state_fg: Role,
    x: usize,
    y: usize,
    w: usize,
) {
    let bg = if selected {
        Role::Selection
    } else {
        Role::Panel
    };
    let title = if job.output.is_empty() {
        &job.job_id
    } else {
        &job.output
    };
    let mut top = Line::new();
    let marker = if selected { "▸ " } else { "  " };
    push_span(
        &mut top,
        marker,
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    push_span(
        &mut top,
        title.clone(),
        Style::new().fg(Role::Text).bg(bg).bold(),
    );
    push_span(
        &mut top,
        format!("  [{}]", job.state),
        Style::new().fg(state_fg).bg(bg).bold(),
    );
    if !job.encoder.is_empty() {
        push_span(
            &mut top,
            format!("  {}", job.encoder),
            Style::new().fg(Role::Tertiary).bg(bg),
        );
    }
    buffer.fill_rect(x, y, w, 1, ' ', Style::new().bg(bg));
    draw_line(buffer, x, y, &fit_line(&top, w), w);
}

#[allow(clippy::too_many_arguments)]
fn draw_job_progress(
    buffer: &mut CellBuffer,
    app: &App,
    job: &CreatorJob,
    state_fg: Role,
    x: usize,
    y: usize,
    w: usize,
    bar_w: usize,
) {
    let filled = (((job.percent / 100.0) * bar_w as f64).round() as usize).min(bar_w);
    let (full_ch, empty_ch) = if app.unicode {
        ("█", "░")
    } else {
        ("#", "-")
    };
    let bar = format!(
        "  [{}{}] {:>3.0}%",
        full_ch.repeat(filled),
        empty_ch.repeat(bar_w - filled),
        job.percent
    );
    let mut detail = Line::new();
    push_span(&mut detail, bar, Style::new().fg(state_fg));
    if job.fps > 0.0 {
        push_span(
            &mut detail,
            format!(" · {:.1} fps", job.fps),
            Style::new().fg(Role::Secondary),
        );
    }
    if job.eta_seconds > 0.0 {
        push_span(
            &mut detail,
            format!(" · ETA {:.0}s", job.eta_seconds),
            Style::new().fg(Role::Secondary),
        );
    }
    if job.verified {
        push_span(&mut detail, " · verified", Style::new().fg(Role::Success));
    }
    if !job.error.is_empty() {
        push_span(
            &mut detail,
            format!(" · {}", job.error),
            Style::new().fg(Role::Error),
        );
    }
    draw_line(buffer, x, y, &fit_line(&detail, w), w);
}

pub(super) fn draw_queue_row(
    buffer: &mut CellBuffer,
    item: &CreatorQueueItem,
    selected: bool,
    x: usize,
    y: usize,
    w: usize,
) {
    let bg = if selected {
        Role::Selection
    } else {
        Role::Panel
    };
    let st_fg = match item.state.as_str() {
        "published" | "drafted_in_app" => Role::Success,
        "scheduled" | "publishing" => Role::Primary,
        "review" | "missed" => Role::Warning,
        "failed" => Role::Error,
        _ => Role::Secondary,
    };
    let mut line = Line::new();
    let marker = if selected { "▸ " } else { "  " };
    push_span(
        &mut line,
        marker,
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    push_span(
        &mut line,
        format!("{:<10}", short_platform(&item.platform)),
        Style::new().fg(Role::Text).bg(bg).bold(),
    );
    push_span(
        &mut line,
        format!("{:<14} ", format!("[{}]", state_label(item))),
        Style::new().fg(st_fg).bg(bg).bold(),
    );
    let slot: String = item.scheduled_for.chars().take(16).collect();
    push_span(
        &mut line,
        format!("{slot}  "),
        Style::new().fg(Role::Tertiary).bg(bg),
    );
    push_span(
        &mut line,
        item.title.clone(),
        Style::new().fg(Role::Text).bg(bg),
    );
    buffer.fill_rect(x, y, w, 1, ' ', Style::new().bg(bg));
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}

/// The state as a person reads it. A TikTok post waiting to go to the inbox
/// says so; a post sitting in the TikTok inbox is an inbox draft, not published.
fn state_label(item: &CreatorQueueItem) -> String {
    match (item.state.as_str(), item.publish_mode.as_str()) {
        ("drafted_in_app", _) => "inbox draft".to_string(),
        ("scheduled" | "publishing", "inbox") => format!("{} inbox", item.state),
        (state, _) => state.to_string(),
    }
}

fn short_platform(platform: &str) -> &'static str {
    match platform {
        "youtube_long" => "YT 16:9",
        "youtube_short" => "YT Short",
        "instagram_reel" => "IG Reel",
        "instagram_carousel" => "IG Car.",
        "instagram_image" => "IG Image",
        "tiktok_video" => "TT Video",
        "tiktok_carousel" => "TT Car.",
        "x_post" => "X Post",
        "linkedin_post" => "LinkedIn",
        "bluesky_post" => "Bluesky",
        _ => "Post",
    }
}
