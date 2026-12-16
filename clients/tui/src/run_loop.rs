use std::io::{self, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::terminal;
use hutch_tui::app::App;
use hutch_tui::cell::{CellBuffer, Style, render_diff_mode};
use hutch_tui::events::AppEvent;
use hutch_tui::theme::Role;

pub enum Wake {
    Event(Box<AppEvent>),
    Tick,
    Closed,
}

pub fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

pub fn render_once(
    app: &mut App,
    previous: &mut CellBuffer,
    out: &mut io::Stdout,
    width: usize,
    height: usize,
    force: bool,
) -> Result<(), String> {
    let buffer = hutch_tui::ui::render(app, width, height);
    render_diff_mode(previous, &buffer, out, app.theme(), app.color, force)
        .map_err(|error| error.to_string())?;
    app.dirty = false;
    Ok(())
}

pub fn next_event(app: &mut App, rx: &mpsc::Receiver<AppEvent>, start: Instant) -> Wake {
    let now = elapsed_ms(start);
    app.set_motion_time(now);
    let Some(deadline) = app.next_redraw_deadline_ms() else {
        return match rx.recv() {
            Ok(event) => Wake::Event(Box::new(event)),
            Err(_) => Wake::Closed,
        };
    };
    let wait = Duration::from_millis(deadline.saturating_sub(now));
    if wait.is_zero() {
        return Wake::Tick;
    }
    match rx.recv_timeout(wait) {
        Ok(event) => Wake::Event(Box::new(event)),
        Err(mpsc::RecvTimeoutError::Timeout) => Wake::Tick,
        Err(mpsc::RecvTimeoutError::Disconnected) => Wake::Closed,
    }
}

pub fn event_loop(
    app: &mut App,
    rx: mpsc::Receiver<AppEvent>,
    previous: &mut CellBuffer,
    out: &mut io::Stdout,
    width: &mut usize,
    height: &mut usize,
) -> Result<(), String> {
    let mut last_theme = app.theme_index;
    let start = Instant::now();
    while !app.quit_requested {
        handle_wake(app, &rx, start);
        app.set_motion_time(elapsed_ms(start));
        if app.quit_requested || !app.dirty {
            if app.quit_requested {
                break;
            }
            continue;
        }
        let resized = sync_size(app, out, previous, width, height);
        let theme_changed = app.theme_index != last_theme;
        last_theme = app.theme_index;
        render_once(
            app,
            previous,
            out,
            *width,
            *height,
            resized || theme_changed,
        )?;
    }
    Ok(())
}

fn handle_wake(app: &mut App, rx: &mpsc::Receiver<AppEvent>, start: Instant) {
    match next_event(app, rx, start) {
        Wake::Event(event) => match *event {
            AppEvent::Input(input) => app.handle_input(input),
            other => app.update(other),
        },
        Wake::Tick => app.tick_motion(elapsed_ms(start)),
        Wake::Closed => app.quit_requested = true,
    }
}

fn sync_size(
    app: &mut App,
    out: &mut io::Stdout,
    previous: &mut CellBuffer,
    width: &mut usize,
    height: &mut usize,
) -> bool {
    let (next_width, next_height) = terminal::size()
        .map(|(w, h)| (usize::from(w), usize::from(h)))
        .unwrap_or((*width, *height));
    let resized = next_width != *width || next_height != *height;
    if resized {
        *width = next_width;
        *height = next_height;
        let _ = out.write_all(b"\x1b[2J");
        *previous = force_full(*width, *height);
    }
    app.set_viewport(*width, *height);
    resized
}

pub fn force_full(width: usize, height: usize) -> CellBuffer {
    CellBuffer::new(width, height, Style::new().fg(Role::Selection))
}
