use crate::app::App;
use crate::cell::Line;
use crate::logo::{logo_height, logo_width, wordmark_height, wordmark_width};
use crate::ui::components::centered_x;
use crate::ui::composer::{composer_height, composer_max_lines};

use super::{HINT_GAP, HINTS, build_status_lines, hints_width};

pub(super) struct StartLayout {
    pub status_max: usize,
    pub status_lines: Vec<Line>,
    pub use_wordmark: bool,
    pub logo_w: usize,
    pub logo_h: usize,
    pub show_action: bool,
    pub notice_h: usize,
    pub composer_w: usize,
    pub composer_h: usize,
    pub composer_max_lines: usize,
    pub composer_y: usize,
    pub top: usize,
    pub hints_total: usize,
}

struct StartMetrics {
    status_max: usize,
    status_lines: Vec<Line>,
    use_wordmark: bool,
    logo_w: usize,
    logo_h: usize,
    show_action: bool,
    notice_h: usize,
    composer_w: usize,
    hints_total: usize,
    composer_max_lines: usize,
    composer_h: usize,
    total: usize,
}

pub(crate) fn composer_bounds(
    app: &App,
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    if width < 20 || height < 8 {
        return None;
    }
    let layout = compute_layout(app, width, height);
    Some((
        centered_x(width, layout.composer_w),
        layout.composer_y,
        layout.composer_w,
        layout.composer_h,
    ))
}

pub(super) fn compute_layout(app: &App, width: usize, height: usize) -> StartLayout {
    let compact = width < 100 || height < 30;
    let status_max =
        width
            .saturating_sub(4)
            .min(if compact { width.saturating_sub(4) } else { 88 });
    let status_lines = build_status_lines(app, status_max, compact);
    let use_wordmark = compact;
    let show_action = app
        .status
        .as_ref()
        .is_some_and(|status| status.needs_start())
        || app.daemon_starting;
    let notice_h = usize::from(app.notice.is_some());
    let composer_w = if compact {
        width.saturating_sub(4)
    } else {
        (width * 72 / 100).max(60).min(width.saturating_sub(4))
    };
    let hints_total = hints_width(&HINTS, HINT_GAP);
    let mut metrics = StartMetrics {
        status_max,
        status_lines,
        use_wordmark,
        logo_w: logo_width_for(app, use_wordmark),
        logo_h: logo_height_for(app, use_wordmark),
        show_action,
        notice_h,
        composer_w,
        hints_total,
        composer_max_lines: composer_max_lines(app, height),
        composer_h: 0,
        total: 0,
    };
    let (composer_max_lines, composer_h, total) = fit_composer(app, height, &metrics);
    metrics.composer_max_lines = composer_max_lines;
    metrics.composer_h = composer_h;
    metrics.total = total;
    if metrics.total > height && !metrics.use_wordmark {
        metrics.use_wordmark = true;
        metrics.logo_w = logo_width_for(app, true);
        metrics.logo_h = logo_height_for(app, true);
        metrics.total = content_total(&metrics, metrics.composer_h);
    }
    finish_layout(height, metrics)
}

fn logo_width_for(app: &App, wordmark: bool) -> usize {
    if wordmark {
        wordmark_width(app.unicode)
    } else {
        logo_width(app.unicode)
    }
}

fn logo_height_for(app: &App, wordmark: bool) -> usize {
    if wordmark {
        wordmark_height(app.unicode)
    } else {
        logo_height(app.unicode)
    }
}

fn content_total(metrics: &StartMetrics, composer_h: usize) -> usize {
    metrics.logo_h
        + 3
        + metrics.status_lines.len()
        + if metrics.show_action { 2 } else { 0 }
        + if metrics.notice_h == 1 { 2 } else { 0 }
        + 1
        + composer_h
        + 2
}

fn fit_composer(app: &App, height: usize, metrics: &StartMetrics) -> (usize, usize, usize) {
    let mut lines = metrics.composer_max_lines;
    loop {
        let composer_h = composer_height(app, metrics.composer_w, lines);
        let total = content_total(metrics, composer_h);
        if total <= height || lines <= 1 {
            return (lines, composer_h, total);
        }
        lines -= 1;
    }
}

fn finish_layout(height: usize, metrics: StartMetrics) -> StartLayout {
    let top = if metrics.total < height {
        (height - metrics.total) / 2
    } else {
        0
    };
    let composer_y = top
        + metrics.logo_h
        + 4
        + metrics.status_lines.len()
        + if metrics.show_action { 2 } else { 0 }
        + if metrics.notice_h == 1 { 2 } else { 0 };
    StartLayout {
        status_max: metrics.status_max,
        status_lines: metrics.status_lines,
        use_wordmark: metrics.use_wordmark,
        logo_w: metrics.logo_w,
        logo_h: metrics.logo_h,
        show_action: metrics.show_action,
        notice_h: metrics.notice_h,
        composer_w: metrics.composer_w,
        composer_h: metrics.composer_h,
        composer_max_lines: metrics.composer_max_lines,
        composer_y,
        top,
        hints_total: metrics.hints_total,
    }
}
