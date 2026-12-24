//! Voice SSE bridge for the desktop shell. One background thread per active
//! voice stream emits `voice-event` payloads to the webview; no polling loop
//! runs while voice is inactive.

use std::io::{BufRead, BufReader};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use crate::channel::DaemonClient;

pub struct VoiceStream {
    stop: Arc<AtomicBool>,
    socket: Arc<Mutex<Option<TcpStream>>>,
    handle: Option<JoinHandle<()>>,
}

/// Stops any current stream and starts reading the SSE route into
/// `voice-event` payloads `{ stream, event, data }`.
pub fn start(
    slot: &Mutex<Option<VoiceStream>>,
    app: AppHandle,
    client: DaemonClient,
    path: String,
    stream_name: &'static str,
) -> Result<Value, String> {
    stop(slot);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop_flag);
    let socket = Arc::new(Mutex::new(None));
    let thread_socket = Arc::clone(&socket);
    let handle = thread::spawn(move || match client.connect_stream(&path) {
        Ok(stream) => {
            if let Ok(cloned) = stream.try_clone()
                && let Ok(mut guard) = thread_socket.lock()
            {
                *guard = Some(cloned);
            }
            read_stream(&app, stream, &thread_stop, stream_name);
            if let Ok(mut guard) = thread_socket.lock() {
                guard.take();
            }
        }
        Err(message) => emit_transport(&app, stream_name, &message),
    });
    *slot
        .lock()
        .map_err(|error| format!("the voice stream is unavailable: {error}"))? =
        Some(VoiceStream {
            stop: stop_flag,
            socket,
            handle: Some(handle),
        });
    Ok(json!({ "subscribed": true, "stream": stream_name }))
}

/// Stops the active stream thread immediately by shutting down its socket.
pub fn stop(slot: &Mutex<Option<VoiceStream>>) {
    let stream = slot.lock().ok().and_then(|mut guard| guard.take());
    if let Some(mut stream) = stream {
        stream.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = stream.socket.lock()
            && let Some(sock) = guard.take()
        {
            let _ = sock.shutdown(Shutdown::Both);
        }
        if let Some(handle) = stream.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_stream(app: &AppHandle, stream: TcpStream, stop: &AtomicBool, name: &'static str) {
    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    if let Err(error) = reader.read_line(&mut status) {
        emit_transport(app, name, &error.to_string());
        return;
    }
    if !status.starts_with("HTTP/1.1 200") && !status.starts_with("HTTP/1.0 200") {
        emit_transport(app, name, status.trim());
        return;
    }
    let mut event = String::new();
    let mut data_lines: Vec<String> = Vec::new();
    let mut line = String::new();
    while !stop.load(Ordering::SeqCst) {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => {
                if !stop.load(Ordering::SeqCst) {
                    emit_transport(app, name, "the voice event stream closed");
                }
                return;
            }
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => {
                if !stop.load(Ordering::SeqCst) {
                    emit_transport(app, name, &error.to_string());
                }
                return;
            }
        }
        let text = line.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            dispatch(app, name, &event, &data_lines);
            event.clear();
            data_lines.clear();
        } else if let Some(rest) = text.strip_prefix("event:") {
            event = rest.trim().to_string();
        } else if let Some(rest) = text.strip_prefix("data:") {
            data_lines.push(rest.trim_start().to_string());
        }
    }
}

fn dispatch(app: &AppHandle, stream: &'static str, event: &str, lines: &[String]) {
    if event.is_empty() || lines.is_empty() {
        return;
    }
    let Ok(value) = serde_json::from_str::<Value>(&lines.join("\n")) else {
        return;
    };
    let _ = app.emit(
        "voice-event",
        json!({ "stream": stream, "event": event, "data": value }),
    );
}

fn emit_transport(app: &AppHandle, stream: &'static str, message: &str) {
    let _ = app.emit(
        "voice-event",
        json!({
            "stream": stream,
            "event": "voice.transport",
            "data": { "message": message },
        }),
    );
}
