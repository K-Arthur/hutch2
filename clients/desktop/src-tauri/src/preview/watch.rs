use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use super::ChangeSink;
use super::server::Session;

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const DEBOUNCE: Duration = Duration::from_millis(150);

pub(super) struct StopHandle {
    sender: mpsc::Sender<()>,
    join: JoinHandle<()>,
}

impl StopHandle {
    pub(super) fn stop(self) {
        let _ = self.sender.send(());
        let _ = self.join.join();
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// Poll the entry file and every asset already served for this token. Size and
/// mtime (nanoseconds where the OS provides them) drive change detection, and
/// bursts of writes coalesce behind a 150 ms debounce before one notification.
pub(super) fn spawn(session: Arc<Session>, sink: ChangeSink) -> StopHandle {
    let (sender, receiver) = mpsc::channel::<()>();
    let join = thread::spawn(move || watch_loop(session, sink, receiver));
    StopHandle { sender, join }
}

fn watch_loop(session: Arc<Session>, sink: ChangeSink, receiver: mpsc::Receiver<()>) {
    let mut baseline: HashMap<String, Option<Stamp>> = HashMap::new();
    let mut changed: BTreeSet<String> = BTreeSet::new();
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let mut last_change: Option<Instant> = None;
    loop {
        scan(
            &session,
            &mut baseline,
            &mut changed,
            &mut missing,
            &mut last_change,
        );
        let wait = next_wait(&last_change);
        match receiver.recv_timeout(wait) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if session.is_expired() {
            break;
        }
        if should_emit(&last_change) {
            emit(&session, &sink, &mut changed, &mut missing);
            last_change = None;
        }
    }
}

fn scan(
    session: &Session,
    baseline: &mut HashMap<String, Option<Stamp>>,
    changed: &mut BTreeSet<String>,
    missing: &mut BTreeSet<String>,
    last_change: &mut Option<Instant>,
) {
    for relative in session.watched_paths() {
        let current = stamp(&session.workspace_root.join(&relative));
        let previous = baseline.get(&relative).cloned();
        if previous.is_none() && !baseline.contains_key(&relative) {
            baseline.insert(relative, current);
            continue;
        }
        if previous.as_ref() != Some(&current) {
            baseline.insert(relative.clone(), current.clone());
            changed.insert(relative.clone());
            if current.is_none() {
                missing.insert(relative);
            } else {
                missing.remove(&relative);
            }
            *last_change = Some(Instant::now());
        }
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().ok();
    Some(Stamp {
        len: metadata.len(),
        modified,
    })
}

fn next_wait(last_change: &Option<Instant>) -> Duration {
    match last_change {
        Some(instant) => {
            let elapsed = instant.elapsed();
            if elapsed >= DEBOUNCE {
                Duration::from_millis(1)
            } else {
                (DEBOUNCE - elapsed).max(Duration::from_millis(1))
            }
        }
        None => POLL_INTERVAL,
    }
}

fn should_emit(last_change: &Option<Instant>) -> bool {
    last_change.is_some_and(|instant| instant.elapsed() >= DEBOUNCE)
}

fn emit(
    session: &Session,
    sink: &ChangeSink,
    changed: &mut BTreeSet<String>,
    missing: &mut BTreeSet<String>,
) {
    let changed_paths: Vec<String> = changed.iter().cloned().collect();
    let missing_paths: Vec<String> = missing.iter().cloned().collect();
    changed.clear();
    missing.clear();
    if !changed_paths.is_empty() {
        sink(&session.token, &changed_paths, &missing_paths);
    }
}
