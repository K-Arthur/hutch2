//! Rate-limit-aware async polling loop, RAII cancel-on-drop guard, and
//! deterministic disk cache under `<app-data>/media/videogen/cache/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::json::{self, Json};
use crate::provider::HttpTransport;
use crate::sha256::sha256_hex;

use super::VideoGenAdapter;
use super::types::{
    GenJobHandle, GenJobStatus, GeneratedAsset, VideoGenError, VideoGenErrorKind, VideoGenRequest,
};

pub const MIN_POLL_INTERVAL_S: u64 = 5;
pub const DEFAULT_MAX_BACKOFF_S: u64 = 60;
pub const DEFAULT_TIMEOUT_S: u64 = 600;
pub const DEFAULT_MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct PollPolicy {
    pub min_interval_s: u64,
    pub max_backoff_s: u64,
    pub timeout_s: u64,
    pub max_download_bytes: u64,
}

impl Default for PollPolicy {
    fn default() -> Self {
        Self {
            min_interval_s: MIN_POLL_INTERVAL_S,
            max_backoff_s: DEFAULT_MAX_BACKOFF_S,
            timeout_s: DEFAULT_TIMEOUT_S,
            max_download_bytes: DEFAULT_MAX_DOWNLOAD_BYTES,
        }
    }
}

impl PollPolicy {
    pub fn effective_min_interval(&self) -> Duration {
        Duration::from_secs(self.min_interval_s.max(MIN_POLL_INTERVAL_S))
    }
}

pub trait PollClock: Send + Sync {
    fn now(&self) -> Instant;
    /// Sleep for `dur`, returning `true` immediately if `cancel` becomes true.
    fn sleep_interruptible(&self, dur: Duration, cancel: &AtomicBool) -> bool;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemPollClock;

impl PollClock for SystemPollClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep_interruptible(&self, dur: Duration, cancel: &AtomicBool) -> bool {
        let step = Duration::from_millis(50);
        let mut remaining = dur;
        while !remaining.is_zero() {
            if cancel.load(Ordering::SeqCst) {
                return true;
            }
            let slice = remaining.min(step);
            std::thread::sleep(slice);
            remaining = remaining.saturating_sub(slice);
        }
        cancel.load(Ordering::SeqCst)
    }
}

/// RAII guard that cancels the remote job cleanly if dropped before finish.
pub struct ActiveJobGuard<'a> {
    adapter: &'a dyn VideoGenAdapter,
    handle: GenJobHandle,
    api_key: Option<String>,
    transport: Arc<dyn HttpTransport>,
    cancel_flag: Arc<AtomicBool>,
    finished: bool,
}

impl<'a> ActiveJobGuard<'a> {
    pub fn new(
        adapter: &'a dyn VideoGenAdapter,
        handle: GenJobHandle,
        api_key: Option<String>,
        transport: Arc<dyn HttpTransport>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Self {
        Self {
            adapter,
            handle,
            api_key,
            transport,
            cancel_flag,
            finished: false,
        }
    }

    pub fn mark_finished(&mut self) {
        self.finished = true;
    }

    pub fn handle(&self) -> &GenJobHandle {
        &self.handle
    }
}

impl Drop for ActiveJobGuard<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.cancel_flag.store(true, Ordering::SeqCst);
        let _ = self.adapter.cancel(
            &self.handle,
            self.api_key.as_deref(),
            self.transport.as_ref(),
        );
    }
}

#[derive(Clone, Debug)]
pub struct CompletedRemote {
    pub download_url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_s: Option<f64>,
    pub sha256: Option<String>,
    pub seed: Option<u64>,
    pub polls: u64,
    pub rate_limited_count: u64,
}

/// Poll until completion, cancellation, error, or deadline. Always enforces
/// at least 5 s spacing and honors `429 Retry-After` with exponential backoff.
pub fn run_poll_loop(
    guard: &mut ActiveJobGuard<'_>,
    policy: &PollPolicy,
    clock: &dyn PollClock,
    mut on_progress: impl FnMut(&str, Option<f64>, u64, u64),
) -> Result<CompletedRemote, VideoGenError> {
    let min_interval = policy.effective_min_interval();
    let max_backoff = Duration::from_secs(policy.max_backoff_s.max(MIN_POLL_INTERVAL_S));
    let timeout = Duration::from_secs(policy.timeout_s.max(1));
    let started = clock.now();
    let mut state = PollState {
        delay: min_interval,
        polls: 0,
        rate_limits: 0,
    };
    loop {
        check_deadline_or_cancel(guard, clock, started, timeout, policy.timeout_s)?;
        if clock.sleep_interruptible(state.delay, &guard.cancel_flag) {
            return Err(cancelled_error());
        }
        state.polls += 1;
        let reply = guard.adapter.poll(
            &guard.handle,
            guard.api_key.as_deref(),
            guard.transport.as_ref(),
        );
        if let Some(done) = handle_poll_reply(
            guard,
            reply,
            min_interval,
            max_backoff,
            &mut state,
            &mut on_progress,
        )? {
            return Ok(done);
        }
    }
}

struct PollState {
    delay: Duration,
    polls: u64,
    rate_limits: u64,
}

fn cancelled_error() -> VideoGenError {
    VideoGenError::new(
        VideoGenErrorKind::Cancelled,
        "videogen_cancelled",
        "video generation cancelled",
    )
}

fn check_deadline_or_cancel(
    guard: &ActiveJobGuard<'_>,
    clock: &dyn PollClock,
    started: Instant,
    timeout: Duration,
    timeout_s: u64,
) -> Result<(), VideoGenError> {
    if guard.cancel_flag.load(Ordering::SeqCst) {
        return Err(cancelled_error());
    }
    if clock.now().saturating_duration_since(started) >= timeout {
        return Err(VideoGenError::new(
            VideoGenErrorKind::Timeout,
            "videogen_timeout",
            format!("video generation exceeded {timeout_s}s timeout"),
        ));
    }
    Ok(())
}

fn handle_poll_reply(
    guard: &mut ActiveJobGuard<'_>,
    reply: Result<GenJobStatus, VideoGenError>,
    min_interval: Duration,
    max_backoff: Duration,
    state: &mut PollState,
    on_progress: &mut impl FnMut(&str, Option<f64>, u64, u64),
) -> Result<Option<CompletedRemote>, VideoGenError> {
    match reply {
        Ok(GenJobStatus::Pending) => {
            state.delay = min_interval;
            on_progress("polling", None, state.polls, state.rate_limits);
            Ok(None)
        }
        Ok(GenJobStatus::Running { progress_pct }) => {
            state.delay = min_interval;
            on_progress("running", progress_pct, state.polls, state.rate_limits);
            Ok(None)
        }
        Ok(GenJobStatus::Succeeded {
            download_url,
            width,
            height,
            duration_s,
            sha256,
            seed,
        }) => {
            guard.mark_finished();
            Ok(Some(CompletedRemote {
                download_url,
                width,
                height,
                duration_s,
                sha256,
                seed,
                polls: state.polls,
                rate_limited_count: state.rate_limits,
            }))
        }
        Ok(GenJobStatus::Failed { code, message, .. }) => {
            guard.mark_finished();
            Err(VideoGenError::new(
                VideoGenErrorKind::Permanent,
                &code,
                message,
            ))
        }
        Ok(GenJobStatus::Cancelled) => {
            guard.mark_finished();
            Err(cancelled_error())
        }
        Err(err) => handle_poll_error(guard, err, min_interval, max_backoff, state, on_progress),
    }
}

fn handle_poll_error(
    guard: &mut ActiveJobGuard<'_>,
    err: VideoGenError,
    min_interval: Duration,
    max_backoff: Duration,
    state: &mut PollState,
    on_progress: &mut impl FnMut(&str, Option<f64>, u64, u64),
) -> Result<Option<CompletedRemote>, VideoGenError> {
    if let VideoGenErrorKind::RateLimited { retry_after_s } = err.kind {
        state.rate_limits += 1;
        let doubled = state.delay.saturating_mul(2);
        let hinted = retry_after_s
            .map(Duration::from_secs)
            .unwrap_or(Duration::ZERO);
        state.delay = doubled.max(hinted).max(min_interval).min(max_backoff);
        on_progress("rate_limited", None, state.polls, state.rate_limits);
        return Ok(None);
    }
    if err.kind == VideoGenErrorKind::Transient {
        state.delay = state
            .delay
            .saturating_mul(2)
            .max(min_interval)
            .min(max_backoff);
        return Ok(None);
    }
    guard.mark_finished();
    Err(err)
}

pub fn cache_key(req: &VideoGenRequest) -> String {
    sha256_hex(req.to_json().to_string().as_bytes())
}

pub fn cache_dir(app_data: &Path) -> PathBuf {
    app_data.join("media").join("videogen").join("cache")
}

pub fn cache_entry_dir(app_data: &Path, key: &str) -> PathBuf {
    cache_dir(app_data).join(key)
}

pub fn lookup_cache(app_data: &Path, key: &str) -> Option<(GeneratedAsset, Json)> {
    let dir = cache_entry_dir(app_data, key);
    let clip = dir.join("clip.mp4");
    let meta_path = dir.join("meta.json");
    if !clip.is_file() || !meta_path.is_file() {
        return None;
    }
    let meta_text = fs::read_to_string(&meta_path).ok()?;
    let meta = json::parse(&meta_text).ok()?;
    let size = fs::metadata(&clip).ok()?.len();
    let sha = meta
        .get("sha256")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    Some((
        GeneratedAsset {
            path: clip.to_string_lossy().to_string(),
            sha256: sha,
            bytes: size,
        },
        meta,
    ))
}

pub fn write_cache_meta(app_data: &Path, key: &str, meta: &Json) -> Result<(), VideoGenError> {
    let dir = cache_entry_dir(app_data, key);
    fs::create_dir_all(&dir).map_err(|err| {
        VideoGenError::new(
            VideoGenErrorKind::Transient,
            "videogen_cache_failed",
            format!("cannot create cache dir: {err}"),
        )
    })?;
    crate::supervisor::paths::write_atomic(&dir.join("meta.json"), &format!("{meta}\n")).map_err(
        |err| {
            VideoGenError::new(
                VideoGenErrorKind::Transient,
                "videogen_cache_failed",
                format!("cannot write cache meta: {err}"),
            )
        },
    )?;
    evict_cache_if_needed(app_data, DEFAULT_CACHE_MAX_BYTES);
    Ok(())
}

pub fn evict_cache_if_needed(app_data: &Path, max_bytes: u64) {
    let root = cache_dir(app_data);
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    let mut items: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let clip = path.join("clip.mp4");
        let Ok(meta) = fs::metadata(&clip) else {
            continue;
        };
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        total = total.saturating_add(meta.len());
        items.push((modified, meta.len(), path));
    }
    if total <= max_bytes {
        return;
    }
    items.sort_by_key(|(time, _, _)| *time);
    for (_, size, path) in items {
        if total <= max_bytes {
            break;
        }
        if fs::remove_dir_all(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}
