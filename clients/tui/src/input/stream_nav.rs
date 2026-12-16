use std::collections::HashSet;

use crate::app::App;
use crate::transcript::{Item, is_terminal_state};
use crate::ui::transcript::{group_for_index, navigation_starts};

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

pub(super) fn step_or_scroll(
    app: &mut App,
    items: &[Item],
    current: usize,
    delta: isize,
    private: bool,
) -> usize {
    if !private && delta.abs() == 1 {
        let vp_lines = app.viewport_height.saturating_sub(14).max(4);
        let content_w = app.viewport_width.saturating_sub(36).max(20);
        let block_lines = crate::ui::transcript::block_content_len(app, items, current, content_w);
        if block_lines > vp_lines {
            let max_scroll = block_lines - vp_lines;
            if delta > 0 && app.work.t6.stream_inner_scroll < max_scroll {
                app.work.t6.stream_inner_scroll += 1;
                return current;
            }
            if delta < 0 && app.work.t6.stream_inner_scroll > 0 {
                app.work.t6.stream_inner_scroll -= 1;
                return current;
            }
        }
    }
    let next = step(app, items, current, delta, private);
    if !private && next != current {
        app.work.t6.stream_inner_scroll = 0;
    }
    next
}

pub(super) fn update_new_below(app: &mut App, items: &[Item]) {
    if app.focus != crate::app::Focus::Stream {
        app.work.t6.stream_new_below = 0;
        return;
    }
    let targets = targets(app, items, false);
    let last = targets.last().copied().unwrap_or(0);
    let cur = app.stream_focus.unwrap_or(last);
    if cur >= last {
        app.work.t6.stream_new_below = 0;
    } else {
        app.work.t6.stream_new_below = targets.iter().filter(|&&idx| idx > cur).count();
    }
}

pub(super) fn edge(app: &App, items: &[Item], newest: bool, private: bool) -> usize {
    let targets = targets(app, items, private);
    if newest {
        targets.last().copied().unwrap_or(0)
    } else {
        targets.first().copied().unwrap_or(0)
    }
}

pub(super) fn toggle(app: &mut App, items: &[Item], index: usize, private: bool) {
    if app.compact_density() {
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
        let key = group_for_index(items, index, true, terminal)
            .map(|(key, _)| key)
            .unwrap_or(index);
        let set = if private {
            &mut app.private.expanded
        } else {
            &mut app.compact_expanded
        };
        toggle_set(set, key);
    } else {
        let set = if private {
            &mut app.private.collapsed
        } else {
            &mut app.collapsed
        };
        toggle_set(set, index);
    }
}

fn toggle_set(set: &mut HashSet<usize>, key: usize) {
    if set.contains(&key) {
        set.remove(&key);
    } else {
        set.insert(key);
    }
}
