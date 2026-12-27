use std::io::{self, BufReader};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::json::Json;
use crate::provider::Router;

use super::http::{self, Request, Response};
use super::{Lookup, ProxyAttribution};

struct ServerState {
    router: Arc<Router>,
    attribution: Arc<ProxyAttribution>,
}

pub(super) fn spawn(
    listener: TcpListener,
    router: Arc<Router>,
    attribution: Arc<ProxyAttribution>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    let state = Arc::new(ServerState {
        router,
        attribution,
    });
    thread::spawn(move || serve(listener, state, stop))
}

fn serve(listener: TcpListener, state: Arc<ServerState>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let _ = stream.set_nodelay(true);
                let state = Arc::clone(&state);
                thread::spawn(move || handle(state, stream));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                eprintln!("hutch proxy: accept failed: {error}");
                break;
            }
        }
    }
}

fn handle(state: Arc<ServerState>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
    let cloned = match stream.try_clone() {
        Ok(cloned) => cloned,
        Err(error) => {
            eprintln!("hutch proxy: cannot clone socket: {error}");
            return;
        }
    };
    let mut reader = BufReader::new(cloned);
    let outcome = match http::read_request(&mut reader) {
        Ok(Some(request)) => respond_request(&state, &mut stream, &request),
        Ok(None) => return,
        Err(error) => http::respond(&mut stream, &Response::error(400, error.to_string())),
    };
    if let Err(error) = outcome {
        eprintln!("hutch proxy: cannot write response: {error}");
    }
}

fn respond_request(
    state: &ServerState,
    stream: &mut TcpStream,
    request: &Request,
) -> io::Result<()> {
    let lookup = state.attribution.resolve(request.bearer.as_deref());
    if matches!(lookup, Lookup::Unknown) {
        return http::respond(
            stream,
            &Response::error(
                401,
                "the provider proxy needs a token Hutch minted for an agent or run",
            ),
        );
    }
    if request.method == "GET" && request.path.ends_with("/models") {
        return respond_models(state, stream);
    }
    if request.method != "POST" || !request.path.ends_with("/chat/completions") {
        return http::respond(
            stream,
            &Response::error(
                404,
                format!("no proxy route for {} {}", request.method, request.path),
            ),
        );
    }
    respond_chat(state, stream, request, lookup)
}

fn respond_models(state: &ServerState, stream: &mut TcpStream) -> io::Result<()> {
    match state.router.models_json() {
        Ok(list) => http::respond(stream, &Response::json(200, &list)),
        Err(error) => http::respond(stream, &Response::error(502, error.message)),
    }
}

fn respond_chat(
    state: &ServerState,
    stream: &mut TcpStream,
    request: &Request,
    lookup: Lookup,
) -> io::Result<()> {
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            return http::respond(
                stream,
                &Response::error(400, format!("invalid JSON body: {error}")),
            );
        }
    };
    let Lookup::Active(active) = lookup else {
        return http::respond(
            stream,
            &Response::error(
                503,
                "no live run is attributed to this agent's provider request",
            ),
        );
    };
    let content_type = if body.get("stream").and_then(Json::as_bool).unwrap_or(false) {
        "text/event-stream; charset=utf-8"
    } else {
        "application/json; charset=utf-8"
    };
    let (outcome, started) = {
        let mut writer = http::StreamResponder::new(stream);
        let mut emit = |bytes: &[u8]| writer.chunk(bytes, content_type).map_err(|e| e.to_string());
        let outcome = state.router.run_proxied(
            &active.run_id,
            &active.conversation_id,
            &active.bot_id,
            active.pinned.as_ref(),
            &body,
            active.persistent,
            Some(active.cancel.clone()),
            &mut emit,
        );
        (outcome, writer.started())
    };
    respond_outcome(stream, (outcome, started))
}

fn respond_outcome(
    stream: &mut TcpStream,
    outcome: (
        Result<crate::provider::ProxyResponse, crate::provider::RouterError>,
        bool,
    ),
) -> io::Result<()> {
    match outcome {
        (Ok(response), false) => http::respond(
            stream,
            &Response {
                status: 200,
                content_type: response.content_type,
                body: response.body,
            },
        ),
        (Ok(_), true) => Ok(()),
        (Err(error), true) => {
            eprintln!("hutch proxy: stream ended early: {}", error.message);
            Ok(())
        }
        (Err(error), false) => http::respond(stream, &Response::error(502, error.message)),
    }
}
