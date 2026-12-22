use std::io::BufReader;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::json::Json;
use crate::provider::Router;

use super::ProxyAttribution;
use super::http::{self, Request, Response};

const ACCEPT_POLL: Duration = Duration::from_millis(20);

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
    if let Err(error) = listener.set_nonblocking(true) {
        eprintln!("hutch proxy: cannot make listener non-blocking: {error}");
        return;
    }
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let state = Arc::clone(&state);
                thread::spawn(move || handle(state, stream));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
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
    let response = match http::read_request(&mut reader) {
        Ok(Some(request)) => dispatch(&state, &request),
        Ok(None) => return,
        Err(error) => Response::error(400, error.to_string()),
    };
    if let Err(error) = http::respond(&mut stream, &response) {
        eprintln!("hutch proxy: cannot write response: {error}");
    }
}

fn dispatch(state: &ServerState, request: &Request) -> Response {
    if request.method == "GET" && request.path.ends_with("/models") {
        return Response::json(
            200,
            &Json::object(vec![
                ("object", Json::string("list")),
                ("data", Json::Array(vec![])),
            ]),
        );
    }
    if request.method != "POST" || !request.path.ends_with("/chat/completions") {
        return Response::error(
            404,
            format!("no proxy route for {} {}", request.method, request.path),
        );
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return Response::error(400, format!("invalid JSON body: {error}")),
    };
    let Some(active) = state.attribution.current() else {
        return Response::error(
            503,
            "no active ACP run is attributed to this provider request",
        );
    };
    match state.router.run_proxied(
        &active.run_id,
        &active.conversation_id,
        &active.bot_id,
        active.pinned.as_ref(),
        &body,
    ) {
        Ok(response) => Response {
            status: 200,
            content_type: response.content_type,
            body: response.body,
        },
        Err(error) => Response::error(502, error.message),
    }
}
