//! Decides whether a scheduled or triggered firing may start work.
//!
//! A paused assistant starts nothing on its own. If its pause state cannot be
//! read the firing is skipped too, with a distinct reason, because starting
//! work for an assistant the user may have stopped is the worse mistake. The
//! cause is logged so the skipped record is not a mystery.

use std::path::Path;

use crate::bots::pause;

pub(super) const UNREADABLE: &str = "pause_state_unreadable";

pub(super) fn skip_reason(app_data: &Path, bot_id: &str) -> Option<&'static str> {
    match pause::read(app_data, bot_id) {
        Ok(state) if state.paused => Some(pause::REASON),
        Ok(_) => None,
        Err(error) => {
            eprintln!("hutch scheduler: skipping {bot_id}: {error}");
            Some(UNREADABLE)
        }
    }
}
