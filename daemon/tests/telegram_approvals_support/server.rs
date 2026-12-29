use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use hutch_daemon::json::{self, Json};

#[derive(Default)]
pub struct ServerState {
    pub updates: VecDeque<Json>,
    pub sent: Vec<Json>,
    pub answers: Vec<Json>,
    pub edits: Vec<Json>,
    next_update: i64,
    next_message: i64,
    next_callback: i64,
}

pub struct TelegramServer {
    pub state: Arc<Mutex<ServerState>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    address: std::net::SocketAddr,
}

impl TelegramServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind telegram fixture");
        let address = listener.local_addr().expect("address");
        listener.set_nonblocking(true).expect("nonblocking");
        let state = Arc::new(Mutex::new(ServerState {
            next_update: 1,
            next_message: 1,
            next_callback: 1,
            ..ServerState::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let state = Arc::clone(&thread_state);
                        thread::spawn(move || handle_connection(stream, state));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        Self {
            state,
            stop,
            handle: Some(handle),
            address,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    pub fn push_callback(
        &self,
        sender: i64,
        chat_id: i64,
        message_id: i64,
        data: &str,
        chat_type: &str,
    ) {
        let mut state = self.state.lock().expect("state");
        let update_id = state.next_update;
        state.next_update += 1;
        let callback_id = format!("cb-{}", state.next_callback);
        state.next_callback += 1;
        state.updates.push_back(Json::object(vec![
            ("update_id", Json::from(update_id)),
            (
                "callback_query",
                Json::object(vec![
                    ("id", Json::string(&callback_id)),
                    ("from", Json::object(vec![("id", Json::from(sender))])),
                    (
                        "message",
                        Json::object(vec![
                            ("message_id", Json::from(message_id)),
                            (
                                "chat",
                                Json::object(vec![
                                    ("id", Json::from(chat_id)),
                                    ("type", Json::string(chat_type)),
                                ]),
                            ),
                        ]),
                    ),
                    ("data", Json::string(data)),
                ]),
            ),
        ]));
    }

    pub fn sent_messages(&self) -> Vec<Json> {
        self.state.lock().expect("state").sent.clone()
    }

    pub fn prompts(&self) -> Vec<Json> {
        self.sent_messages()
            .into_iter()
            .filter(|message| {
                message
                    .get("reply_markup")
                    .is_some_and(|markup| !matches!(markup, Json::Null))
            })
            .collect()
    }

    pub fn answers(&self) -> Vec<Json> {
        self.state.lock().expect("state").answers.clone()
    }

    pub fn edits(&self) -> Vec<Json> {
        self.state.lock().expect("state").edits.clone()
    }
}

impl Drop for TelegramServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<ServerState>>) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if let Some((head, body)) = split_request(&data) {
            let length = content_length(head);
            if body.len() >= length {
                let request_head = String::from_utf8_lossy(head).to_string();
                let response = respond(&request_head, &body[..length], &state);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                return;
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(count) => data.extend_from_slice(&chunk[..count]),
        }
    }
}

fn split_request(data: &[u8]) -> Option<(&[u8], &[u8])> {
    data.windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| (&data[..index], &data[index + 4..]))
}

fn content_length(head: &[u8]) -> usize {
    String::from_utf8_lossy(head)
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

fn respond(head: &str, body: &[u8], state: &Arc<Mutex<ServerState>>) -> String {
    let path = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let path_only = path.split('?').next().unwrap_or(path);
    let action = path_only.rsplit('/').next().unwrap_or("");
    let payload = json::parse(&String::from_utf8_lossy(body)).unwrap_or(Json::Null);
    let response = dispatch(action, path, &payload, state);
    let text = response.to_string();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
}

fn dispatch(action: &str, path: &str, payload: &Json, state: &Arc<Mutex<ServerState>>) -> Json {
    match action {
        "getUpdates" => get_updates(path, state),
        "sendMessage" => send_message(payload, state),
        "answerCallbackQuery" => {
            state.lock().expect("state").answers.push(payload.clone());
            ok_result(Json::from(true))
        }
        "editMessageText" => edit_message(payload, state),
        _ => Json::object(vec![
            ("ok", Json::from(false)),
            ("description", Json::string("unknown method")),
        ]),
    }
}

fn ok_result(result: Json) -> Json {
    Json::object(vec![("ok", Json::from(true)), ("result", result)])
}

fn get_updates(path: &str, state: &Arc<Mutex<ServerState>>) -> Json {
    let offset: i64 = path
        .split('?')
        .nth(1)
        .and_then(|query| {
            query.split('&').find_map(|pair| {
                pair.strip_prefix("offset=")
                    .and_then(|value| value.parse().ok())
            })
        })
        .unwrap_or(0);
    let state = state.lock().expect("state");
    let matching: Vec<Json> = state
        .updates
        .iter()
        .filter(|item| {
            item.get("update_id")
                .and_then(Json::as_i64)
                .is_some_and(|id| id >= offset)
        })
        .cloned()
        .collect();
    ok_result(Json::Array(matching))
}

fn send_message(payload: &Json, state: &Arc<Mutex<ServerState>>) -> Json {
    let mut state = state.lock().expect("state");
    let message_id = state.next_message;
    state.next_message += 1;
    let record = Json::object(vec![
        (
            "chat_id",
            Json::string(payload.get("chat_id").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "text",
            Json::string(payload.get("text").and_then(Json::as_str).unwrap_or("")),
        ),
        ("message_id", Json::from(message_id)),
        (
            "reply_markup",
            payload.get("reply_markup").cloned().unwrap_or(Json::Null),
        ),
    ]);
    state.sent.push(record);
    ok_result(Json::object(vec![
        ("message_id", Json::from(message_id)),
        (
            "chat",
            Json::object(vec![(
                "id",
                payload.get("chat_id").cloned().unwrap_or(Json::Null),
            )]),
        ),
    ]))
}

fn edit_message(payload: &Json, state: &Arc<Mutex<ServerState>>) -> Json {
    if payload.get("message_id").and_then(Json::as_i64).is_none() {
        return Json::object(vec![
            ("ok", Json::from(false)),
            (
                "description",
                Json::string("Bad Request: message_id must be an integer"),
            ),
        ]);
    }
    state.lock().expect("state").edits.push(payload.clone());
    ok_result(Json::object(vec![(
        "message_id",
        payload.get("message_id").cloned().unwrap_or(Json::Null),
    )]))
}
