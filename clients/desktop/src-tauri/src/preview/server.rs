use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::PreviewError;
use super::http::{self, Request};
use super::mime;
use super::paths::{self, MAX_FILE_BYTES, PathError};
use super::watch::StopHandle;

/// Preview tokens expire after 30 minutes without a successful request.
pub(super) const IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const ACCEPT_PAUSE: Duration = Duration::from_millis(10);
const MAX_CONCURRENT_STREAMS: usize = 16;

pub(super) type Sessions = Arc<Mutex<HashMap<String, Arc<Session>>>>;

pub(super) struct Session {
    pub token: String,
    pub workspace_root: PathBuf,
    pub app_data_root: Option<PathBuf>,
    pub entry_relative: String,
    pub entry_absolute: PathBuf,
    pub served: Mutex<HashSet<String>>,
    last_activity: Mutex<Instant>,
    expired_override: AtomicBool,
    watcher: Mutex<Option<StopHandle>>,
}

impl Session {
    pub(super) fn new(
        token: String,
        workspace_root: PathBuf,
        app_data_root: Option<PathBuf>,
        entry_relative: String,
        entry_absolute: PathBuf,
    ) -> Self {
        Self {
            token,
            workspace_root,
            app_data_root,
            entry_relative,
            entry_absolute,
            served: Mutex::new(HashSet::new()),
            last_activity: Mutex::new(Instant::now()),
            expired_override: AtomicBool::new(false),
            watcher: Mutex::new(None),
        }
    }

    pub(super) fn set_watcher(&self, handle: StopHandle) {
        if let Ok(mut slot) = self.watcher.lock() {
            *slot = Some(handle);
        }
    }

    pub(super) fn stop_watcher(&self) {
        let handle = self.watcher.lock().ok().and_then(|mut slot| slot.take());
        if let Some(handle) = handle {
            handle.stop();
        }
    }

    pub(super) fn touch(&self) {
        if let Ok(mut slot) = self.last_activity.lock() {
            *slot = Instant::now();
        }
    }

    pub(super) fn is_expired(&self) -> bool {
        if self.expired_override.load(Ordering::SeqCst) {
            return true;
        }
        self.last_activity
            .lock()
            .map(|slot| slot.elapsed() > IDLE_TIMEOUT)
            .unwrap_or(true)
    }

    #[cfg(test)]
    pub(super) fn force_expired(&self) {
        self.expired_override.store(true, Ordering::SeqCst);
    }

    pub(super) fn track_served(&self, relative: &str) {
        if let Ok(mut set) = self.served.lock() {
            set.insert(relative.to_string());
        }
    }

    pub(super) fn watched_paths(&self) -> Vec<String> {
        let mut paths = vec![self.entry_relative.clone()];
        if let Ok(set) = self.served.lock() {
            paths.extend(set.iter().cloned());
        }
        paths.sort();
        paths.dedup();
        paths
    }
}

pub(super) struct ServerHandle {
    port: u16,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ServerHandle {
    pub(super) fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Bind a loopback-only ephemeral port and serve preview requests until the
/// handle is dropped or stopped.
pub(super) fn start(sessions: Sessions) -> Result<ServerHandle, PreviewError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| {
        PreviewError::new(
            "server_error",
            format!("The preview server could not start: {error}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|error| {
            PreviewError::new(
                "server_error",
                format!("The preview server address is unavailable: {error}"),
            )
        })?
        .port();
    let _ = listener.set_nonblocking(true);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let join = thread::spawn(move || accept_loop(listener, sessions, thread_stop));
    Ok(ServerHandle {
        port,
        stop,
        join: Some(join),
    })
}

fn accept_loop(listener: TcpListener, sessions: Sessions, stop: Arc<AtomicBool>) {
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                if active.load(Ordering::SeqCst) >= MAX_CONCURRENT_STREAMS {
                    serve_connection(&mut stream, &sessions);
                    continue;
                }
                let sessions_ref = Arc::clone(&sessions);
                let active_ref = Arc::clone(&active);
                active_ref.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || {
                    serve_connection(&mut stream, &sessions_ref);
                    active_ref.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_PAUSE);
            }
            Err(_) => break,
        }
    }
}

fn serve_connection(stream: &mut TcpStream, sessions: &Sessions) {
    let request = match http::read_request(stream) {
        Ok(request) => request,
        Err(status) => {
            http::respond_error(stream, "GET", status);
            return;
        }
    };
    if request.method != "GET" && request.method != "HEAD" {
        http::respond_error(stream, &request.method, 405);
        return;
    }
    serve_request(stream, &request, sessions);
}

fn serve_request(stream: &mut TcpStream, request: &Request, sessions: &Sessions) {
    let method = request.method.as_str();
    let Some((token, raw_relative)) = split_target(&request.target) else {
        http::respond_error(stream, method, 404);
        return;
    };
    let Some(session) = lookup_session(sessions, token) else {
        http::respond_error(stream, method, 404);
        return;
    };
    if session.is_expired() {
        http::respond_error(stream, method, 404);
        return;
    }
    let segments = match paths::decode_relative(raw_relative) {
        Ok(segments) => segments,
        Err(_) => {
            http::respond_error(stream, method, 403);
            return;
        }
    };
    let resolved = match paths::resolve_path(
        &session.workspace_root,
        session.app_data_root.as_deref(),
        &segments,
    ) {
        Ok(resolved) => resolved,
        Err(error) => {
            http::respond_error(stream, method, status_for(error));
            return;
        }
    };
    send_resolved(
        stream,
        method,
        request.range.as_deref(),
        &session,
        &resolved,
    );
}

fn send_resolved(
    stream: &mut TcpStream,
    method: &str,
    range: Option<&str>,
    session: &Session,
    resolved: &paths::Resolved,
) {
    if mime::is_html(&resolved.absolute) {
        let Ok(bytes) = fs::read(&resolved.absolute) else {
            http::respond_error(stream, method, 404);
            return;
        };
        if bytes.len() as u64 > MAX_FILE_BYTES {
            http::respond_error(stream, method, 413);
            return;
        }
        session.touch();
        session.track_served(&resolved.relative);
        let body = super::inject::inject_bridge(&bytes);
        http::respond(
            stream,
            method,
            200,
            mime::content_type(&resolved.absolute),
            &body,
        );
        return;
    }
    let Ok(file) = fs::File::open(&resolved.absolute) else {
        http::respond_error(stream, method, 404);
        return;
    };
    let Ok(metadata) = file.metadata() else {
        http::respond_error(stream, method, 404);
        return;
    };
    if metadata.len() > paths::max_bytes_for(&resolved.absolute) {
        http::respond_error(stream, method, 413);
        return;
    }
    session.touch();
    session.track_served(&resolved.relative);
    http::respond_file_stream(
        stream,
        method,
        file,
        metadata.len(),
        mime::content_type(&resolved.absolute),
        range,
    );
}

fn split_target(target: &str) -> Option<(&str, &str)> {
    let path = target.split(['?', '#']).next().unwrap_or("");
    let rest = path.strip_prefix("/p/")?;
    let (token, tail) = rest.split_once('/')?;
    if token.len() != 32
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return None;
    }
    Some((token, tail))
}

fn lookup_session(sessions: &Sessions, token: &str) -> Option<Arc<Session>> {
    let map = sessions.lock().ok()?;
    for session in map.values() {
        if constant_time_eq(session.token.as_bytes(), token.as_bytes()) {
            return Some(Arc::clone(session));
        }
    }
    None
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left_byte, right_byte) in left.iter().zip(right.iter()) {
        difference |= left_byte ^ right_byte;
    }
    difference == 0
}

fn status_for(error: PathError) -> u16 {
    match error {
        PathError::TooLarge => 413,
        PathError::NotFound => 404,
        PathError::Invalid | PathError::Forbidden => 403,
    }
}
