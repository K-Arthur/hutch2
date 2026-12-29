use std::io::{BufReader, ErrorKind};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use crate::json::Json;

use super::problem::Problem;
use super::{ChannelState, http, routes, token};

pub(crate) fn spawn(state: Arc<ChannelState>, listener: TcpListener) -> thread::JoinHandle<()> {
    thread::spawn(move || serve(state, listener))
}

fn serve(state: Arc<ChannelState>, listener: TcpListener) {
    while !state.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                if state.stop.load(Ordering::SeqCst) {
                    break;
                }
                let _ = stream.set_nodelay(true);
                let state = Arc::clone(&state);
                thread::spawn(move || handle(state, stream));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => {
                eprintln!("hutch channel: accept failed: {error}");
                state.request_stop();
                break;
            }
        }
    }
}

fn handle(state: Arc<ChannelState>, mut stream: std::net::TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let cloned = match stream.try_clone() {
        Ok(cloned) => cloned,
        Err(error) => {
            eprintln!("hutch channel: cannot clone the socket: {error}");
            return;
        }
    };
    let mut reader = BufReader::new(cloned);
    let request = match http::read_request(&mut reader) {
        Ok(Some(request)) => request,
        Ok(None) => return,
        Err(error) => {
            respond(
                &mut stream,
                400,
                Problem::new("bad_request", error.to_string()),
            );
            return;
        }
    };
    if request.method == "GET" && request.path == "/healthz" {
        respond_json(
            &mut stream,
            200,
            &Json::object(vec![
                ("status", Json::string("ok")),
                ("service", Json::string("hutch-daemon")),
                ("version", Json::string(env!("CARGO_PKG_VERSION"))),
            ]),
        );
        return;
    }
    if request.path == super::agent_bridge::PATH {
        if let Err(error) = super::agent_bridge::serve(&state, &request, &mut stream) {
            eprintln!("hutch channel: cannot write the bridge response: {error}");
        }
        return;
    }
    if request.path.starts_with(super::hooks_inbound::PREFIX) {
        super::hooks_inbound::serve(&state, &request, &mut stream);
        return;
    }
    if !authorized(&state, &request) {
        respond(
            &mut stream,
            401,
            Problem::new("unauthorized", "a valid bearer token is required"),
        );
        return;
    }
    if let Err(error) = routes::route(&state, &request, &mut stream) {
        respond(
            &mut stream,
            500,
            Problem::new("internal_error", error).retryable(true),
        );
    }
}

fn authorized(state: &ChannelState, request: &http::Request) -> bool {
    let Some(value) = request.header("authorization") else {
        return false;
    };
    let Some(candidate) = value.strip_prefix("Bearer ") else {
        return false;
    };
    token::matches(&state.token, candidate.trim())
}

fn respond(stream: &mut std::net::TcpStream, status: u16, problem: Problem) {
    respond_json(stream, status, &problem.to_json());
}

fn respond_json(stream: &mut std::net::TcpStream, status: u16, value: &Json) {
    if let Err(error) = http::respond_json(stream, status, value) {
        eprintln!("hutch channel: cannot write the response: {error}");
    }
}
