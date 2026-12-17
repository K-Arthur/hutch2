use std::collections::HashSet;

use crate::app::{App, Screen};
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

pub(super) fn step_or_scroll(
    app: &mut App,
    items: &[Item],
    current: usize,
    delta: isize,
    private: bool,
) -> usize {
    if delta.abs() == 1 {
        let (viewport_h, content_w) = transcript_viewport(app, private);
        let visible = viewport_h.saturating_sub(2);
        let block_lines = crate::ui::transcript::block_content_len(app, items, current, content_w);
        if visible > 0 && block_lines > visible {
            let max_scroll = block_lines - visible;
            let inner = if private {
                app.work.t6.private_inner_scroll
            } else {
                app.work.t6.stream_inner_scroll
            };
            if delta > 0 && inner < max_scroll {
                set_inner_scroll(app, private, inner + 1);
                return current;
            }
            if delta < 0 && inner > 0 {
                set_inner_scroll(app, private, inner - 1);
                return current;
            }
        }
    }
    let next = step(app, items, current, delta, private);
    if next != current {
        set_inner_scroll(app, private, 0);
    }
    next
}

fn set_inner_scroll(app: &mut App, private: bool, value: usize) {
    if private {
        app.work.t6.private_inner_scroll = value;
    } else {
        app.work.t6.stream_inner_scroll = value;
    }
}

fn inner_scroll(app: &App, private: bool) -> usize {
    if private {
        app.work.t6.private_inner_scroll
    } else {
        app.work.t6.stream_inner_scroll
    }
}

pub(crate) fn update_new_below(app: &mut App, items: &[Item]) {
    if app.stream_focus.is_none() {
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

pub(super) fn scroll_transcript_keep_focus(app: &mut App, delta: isize, private: bool) {
    let items = if private {
        app.private_timeline()
    } else {
        app.timeline()
    };
    if items.is_empty() {
        return;
    }
    let last = items.len().saturating_sub(1);
    let anchor = if private {
        app.private.stream_focus
    } else {
        app.stream_focus
    };
    let current = anchor.unwrap_or(last);
    if delta > 0 && anchor.is_none() && current == last {
        return;
    }
    let before = inner_scroll(app, private);
    let next = step_or_scroll(app, &items, current, delta, private);
    let after = inner_scroll(app, private);
    let at_live_edge = next == last && delta > 0 && after == before;
    if private {
        if at_live_edge {
            app.private.stream_focus = None;
            app.work.t6.private_inner_scroll = 0;
        } else if anchor.is_some() || next != last || after != before {
            app.private.stream_focus = Some(next);
        }
    } else if at_live_edge {
        app.stream_focus = None;
        app.work.t6.stream_inner_scroll = 0;
        app.work.t6.stream_new_below = 0;
    } else if anchor.is_some() || next != last || after != before {
        app.stream_focus = Some(next);
        update_new_below(app, &items);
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
