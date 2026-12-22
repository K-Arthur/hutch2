use crate::app::{App, Screen};
use crate::transcript::{Item, is_terminal_state};
use crate::ui::transcript::navigation_starts;

pub(super) fn targets(app: &App, items: &[Item], private: bool) -> Vec<usize> {
    let compact = app.compact_density();
    let terminal = if private {
        is_terminal_state(app.private.state())
    } else {
        let state = app
            .current_run
            .as_ref()
            .map(|run| run.state.as_str())
            .unwrap_or(if app.sending { "starting" } else { "completed" });
        is_terminal_state(state)
    };
    navigation_starts(items, compact, terminal)
}

pub(super) fn step(
    app: &App,
    items: &[Item],
    current: usize,
    delta: isize,
    private: bool,
) -> usize {
    if items.is_empty() {
        return current;
    }
    if !app.compact_density() {
        let current = current.min(items.len() - 1);
        return if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            (current + delta as usize).min(items.len() - 1)
        };
    }
    let targets = targets(app, items, private);
    if targets.is_empty() {
        return current;
    }
    let position = targets
        .iter()
        .rposition(|start| *start <= current)
        .unwrap_or(0);
    let next = if delta < 0 {
        position.saturating_sub(delta.unsigned_abs())
    } else {
        (position + delta as usize).min(targets.len() - 1)
    };
    targets[next]
}

fn transcript_viewport(app: &App, private: bool) -> (usize, usize) {
    if private {
        match crate::ui::private::private_geometry(app, app.viewport_width, app.viewport_height) {
            Some(geometry) => (geometry.transcript_h, geometry.content_w),
            None => (0, app.viewport_width.saturating_sub(8).max(20)),
        }
    } else {
        let geometry = crate::ui::chat::chat_geometry(app, app.viewport_width, app.viewport_height);
        (geometry.transcript_h, geometry.content_w)
    }
}

pub(super) fn plan_step_or_scroll(
    app: &App,
    items: &[Item],
    current: usize,
    delta: isize,
    private: bool,
) -> (usize, Option<usize>) {
    if delta.abs() == 1 {
        let (viewport_h, content_w) = transcript_viewport(app, private);
        let visible = viewport_h.saturating_sub(2);
        let block_lines = crate::ui::transcript::block_content_len(app, items, current, content_w);
        if visible > 0 && block_lines > visible {
            let max_scroll = block_lines - visible;
            let inner = inner_scroll(app, private);
            if delta > 0 && inner < max_scroll {
                return (current, Some(inner + 1));
            }
            if delta < 0 && inner > 0 {
                return (current, Some(inner - 1));
            }
        }
    }
    let next = step(app, items, current, delta, private);
    if next != current {
        (next, Some(0))
    } else {
        (next, None)
    }
}

fn inner_scroll(app: &App, private: bool) -> usize {
    if private {
        app.work.t6.private_inner_scroll
    } else {
        app.work.t6.stream_inner_scroll
    }
}

pub(crate) fn new_below_for_focus(app: &App, items: &[Item], focus: Option<usize>) -> usize {
    let Some(cur) = focus else {
        return 0;
    };
    if items.is_empty() {
        return 0;
    }
    if !app.compact_density() {
        let last = items.len() - 1;
        return last.saturating_sub(cur);
    }
    let targets = targets(app, items, false);
    let last = targets.last().copied().unwrap_or(0);
    if cur >= last {
        0
    } else {
        targets.iter().filter(|&&idx| idx > cur).count()
    }
}

pub(crate) fn new_below_count(app: &App, items: &[Item]) -> usize {
    new_below_for_focus(app, items, app.stream_focus)
}

#[derive(Default)]
pub(super) struct ScrollPlan {
    pub focus: Option<Option<usize>>,
    pub inner_scroll: Option<usize>,
    pub new_below: Option<usize>,
}

pub(super) fn plan_scroll(app: &App, items: &[Item], delta: isize, private: bool) -> ScrollPlan {
    if items.is_empty() {
        return ScrollPlan::default();
    }
    let last = items.len().saturating_sub(1);
    let anchor = if private {
        app.private.stream_focus
    } else {
        app.stream_focus
    };
    let current = anchor.unwrap_or(last);
    if delta > 0 && anchor.is_none() && current == last {
        return ScrollPlan::default();
    }
    let before = inner_scroll(app, private);
    let (next, inner_opt) = plan_step_or_scroll(app, items, current, delta, private);
    let after = inner_opt.unwrap_or(before);
    let at_live_edge = next == last && delta > 0 && after == before;
    let mut plan = ScrollPlan {
        inner_scroll: inner_opt,
        ..ScrollPlan::default()
    };
    if at_live_edge {
        plan.focus = Some(None);
        plan.inner_scroll = Some(0);
        if !private {
            plan.new_below = Some(0);
        }
    } else if anchor.is_some() || next != last || after != before {
        plan.focus = Some(Some(next));
        if !private {
            plan.new_below = Some(new_below_for_focus(app, items, Some(next)));
        }
    }
    plan
}

pub(super) fn scroll_transcript_keep_focus(app: &mut App, delta: isize, private: bool) {
    let plan = if private {
        app.with_private_timeline(|items| plan_scroll(app, items, delta, true))
    } else {
        app.with_timeline(|items| plan_scroll(app, items, delta, false))
    };
    apply_scroll_plan(app, plan, private);
}

fn apply_scroll_plan(app: &mut App, plan: ScrollPlan, private: bool) {
    if private {
        if let Some(focus) = plan.focus {
            app.private.stream_focus = focus;
        }
        if let Some(inner) = plan.inner_scroll {
            app.work.t6.private_inner_scroll = inner;
        }
    } else {
        if let Some(focus) = plan.focus {
            app.stream_focus = focus;
        }
        if let Some(inner) = plan.inner_scroll {
            app.work.t6.stream_inner_scroll = inner;
        }
        if let Some(new_below) = plan.new_below {
            app.work.t6.stream_new_below = new_below;
        }
    }
}

impl App {
    pub(crate) fn scroll_transcript_from_composer(&mut self, delta: isize, private: bool) {
        if (private && self.screen == Screen::PrivateChat)
            || (!private && self.screen == Screen::Chat)
        {
            scroll_transcript_keep_focus(self, delta, private);
        }
    }
}

pub(super) fn edge(app: &App, items: &[Item], newest: bool, private: bool) -> usize {
    if items.is_empty() {
        return 0;
    }
    if !app.compact_density() {
        return if newest { items.len() - 1 } else { 0 };
    }
    let targets = targets(app, items, private);
    if newest {
        targets.last().copied().unwrap_or(0)
    } else {
        targets.first().copied().unwrap_or(0)
    }
}
