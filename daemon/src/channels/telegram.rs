use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::channel::ChannelState;
use crate::json::{self, Json};
use crate::provider::{HttpRequest, HttpTransport, SystemHttp};

use super::config::TelegramSettings;
use super::identity;
use super::jobs::{self, Incoming};
use super::records::{self, ChannelTarget};
use super::state;

const TELEGRAM_MAX_CHARS: usize = 4000;

pub struct TelegramWorker {
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: TelegramSettings,
    token: String,
    http: SystemHttp,
    offset: i64,
}

pub fn spawn(
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: TelegramSettings,
    token: String,
) -> JoinHandle<()> {
    let offset = state::load_json(&app_data, "telegram")
        .get("offset")
        .and_then(Json::as_i64)
        .unwrap_or(0);
    let mut worker = TelegramWorker {
        state,
        app_data,
        settings,
        token,
        http: SystemHttp,
        offset,
    };
    thread::spawn(move || worker.run())
}

impl TelegramWorker {
    fn run(&mut self) {
        while !self.stopped() {
            if let Err(error) = self.poll_once() {
                eprintln!("hutch telegram channel: {}", self.redact(&error));
                self.pause(Duration::from_millis(500));
            }
            let state = Arc::clone(&self.state);
            let mut send =
                |target: &ChannelTarget, text: &str| self.send_text(&target.chat_id, text);
            if let Err(error) = jobs::poll_notifications(&state, "telegram", &mut send) {
                eprintln!("hutch telegram channel: {}", self.redact(&error));
            }
            self.pause(Duration::from_millis(100));
        }
    }

    fn stopped(&self) -> bool {
        self.state.stop.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn pause(&self, duration: Duration) {
        let step = Duration::from_millis(50);
        let mut waited = Duration::ZERO;
        while waited < duration && !self.stopped() {
            thread::sleep(step);
            waited += step;
        }
    }

    fn api_url(&self, method: &str) -> String {
        format!(
            "{}/bot{}/{method}",
            self.settings.api_base_url.trim_end_matches('/'),
            self.token
        )
    }

    fn poll_once(&mut self) -> Result<(), String> {
        let url = format!(
            "{}?offset={}&timeout={}",
            self.api_url("getUpdates"),
            self.offset,
            self.settings.poll_timeout_secs
        );
        let request = HttpRequest {
            method: "GET".to_string(),
            url,
            headers: Vec::new(),
            body: None,
        };
        let response = self
            .http
            .send(&request)
            .map_err(|error| self.redact(&error))?;
        if response.status != 200 {
            return Err(format!("getUpdates returned HTTP {}", response.status));
        }
        let value = json::parse(&response.body)
            .map_err(|error| format!("getUpdates returned invalid JSON: {error}"))?;
        if value.get("ok").and_then(Json::as_bool) != Some(true) {
            let description = value
                .get("description")
                .and_then(Json::as_str)
                .unwrap_or("unknown Telegram error");
            return Err(format!("getUpdates failed: {description}"));
        }
        let updates = value
            .get("result")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        for update in updates {
            if self.stopped() {
                break;
            }
            self.process_update(&update)?;
        }
        Ok(())
    }

    fn process_update(&mut self, update: &Json) -> Result<(), String> {
        let Some(update_id) = update.get("update_id").and_then(Json::as_i64) else {
            return Err("Telegram update has no update_id".to_string());
        };
        let Some(message) = update.get("message") else {
            return self.advance(update_id);
        };
        let fields = parse_message(message)?;
        if !identity::telegram_paired(&self.settings.paired_user_id, &fields.sender) {
            return self.refuse_unpaired(
                &fields.sender,
                &fields.chat_id,
                &fields.message_id,
                update_id,
            );
        }
        self.handle_paired(update_id, fields)
    }

    fn handle_paired(&mut self, update_id: i64, fields: MessageFields) -> Result<(), String> {
        let Some(text) = fields.text else {
            let store = jobs::store_of(&self.state)?;
            records::record_refusal(
                &store,
                None,
                "telegram",
                "channel message refused",
                Json::object(vec![
                    ("channel", Json::string("telegram")),
                    ("sender", Json::string(&fields.sender)),
                    ("message_id", Json::string(&fields.message_id)),
                    ("detail", Json::string("unsupported message content")),
                ]),
            )?;
            self.advance(update_id)?;
            let _ = self.send_text(
                &fields.chat_id,
                "Hutch only accepts text messages in this channel.",
            );
            return Ok(());
        };
        let (conversation_key, message) =
            conversation(&fields.sender, &fields.chat_id, &fields.message_id, &text);
        if message.is_empty() {
            self.advance(update_id)?;
            let _ = self.send_text(&fields.chat_id, "Send /new followed by the task.");
            return Ok(());
        }
        let target = ChannelTarget {
            chat_id: fields.chat_id.clone(),
            message_id: fields.message_id.clone(),
            subject: None,
            references: Vec::new(),
        };
        let replies = jobs::handle_incoming(
            &self.state,
            Incoming {
                channel: "telegram".to_string(),
                sender: fields.sender,
                conversation_key,
                message_id: fields.message_id,
                message,
                target,
            },
        );
        self.advance(update_id)?;
        for reply in replies {
            if let Err(error) = self.send_text(&fields.chat_id, &reply) {
                eprintln!("hutch telegram channel: {}", self.redact(&error));
            }
        }
        Ok(())
    }

    fn refuse_unpaired(
        &mut self,
        sender: &str,
        chat_id: &str,
        message_id: &str,
        update_id: i64,
    ) -> Result<(), String> {
        let store = jobs::store_of(&self.state)?;
        records::record_unpaired(
            &store,
            "telegram",
            sender,
            message_id,
            "sender is not the paired Telegram user",
        )?;
        self.advance(update_id)?;
        if let Err(error) = self.send_text(chat_id, identity::REFUSAL_UNPAIRED) {
            eprintln!("hutch telegram channel: {}", self.redact(&error));
        }
        Ok(())
    }

    fn advance(&mut self, update_id: i64) -> Result<(), String> {
        self.offset = update_id + 1;
        let value = Json::object(vec![("offset", Json::from(self.offset))]);
        state::save_json(&self.app_data, "telegram", &value)
    }

    fn send_text(&self, chat_id: &str, text: &str) -> Result<(), String> {
        for chunk in chunk_text(text, TELEGRAM_MAX_CHARS) {
            let body = Json::object(vec![
                ("chat_id", Json::string(chat_id)),
                ("text", Json::string(chunk)),
            ]);
            let request = HttpRequest {
                method: "POST".to_string(),
                url: self.api_url("sendMessage"),
                headers: vec![("Content-Type".to_string(), "application/json".to_string())],
                body: Some(body.to_string()),
            };
            let response = self
                .http
                .send(&request)
                .map_err(|error| self.redact(&error))?;
            if response.status != 200 {
                return Err(format!("sendMessage returned HTTP {}", response.status));
            }
            let value = json::parse(&response.body)
                .map_err(|error| format!("sendMessage returned invalid JSON: {error}"))?;
            if value.get("ok").and_then(Json::as_bool) != Some(true) {
                let description = value
                    .get("description")
                    .and_then(Json::as_str)
                    .unwrap_or("unknown Telegram error");
                return Err(format!("sendMessage failed: {description}"));
            }
        }
        Ok(())
    }

    fn redact(&self, message: &str) -> String {
        if self.token.is_empty() {
            return message.to_string();
        }
        message.replace(&self.token, "<redacted>")
    }
}

struct MessageFields {
    sender: String,
    chat_id: String,
    message_id: String,
    text: Option<String>,
}

fn parse_message(message: &Json) -> Result<MessageFields, String> {
    let sender = message
        .get("from")
        .and_then(|from| from.get("id"))
        .and_then(id_string)
        .ok_or_else(|| "Telegram message has no sender id".to_string())?;
    let chat_id = message
        .get("chat")
        .and_then(|chat| chat.get("id"))
        .and_then(id_string)
        .ok_or_else(|| "Telegram message has no chat id".to_string())?;
    let message_id = message
        .get("message_id")
        .and_then(id_string)
        .ok_or_else(|| "Telegram message has no message_id".to_string())?;
    let text = message
        .get("text")
        .or_else(|| message.get("caption"))
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Ok(MessageFields {
        sender,
        chat_id,
        message_id,
        text,
    })
}

fn id_string(value: &Json) -> Option<String> {
    match value {
        Json::String(text) if !text.is_empty() => Some(text.clone()),
        Json::Int(number) => Some(number.to_string()),
        _ => None,
    }
}

fn conversation(sender: &str, chat_id: &str, message_id: &str, text: &str) -> (String, String) {
    if let Some(rest) = text.strip_prefix("/new") {
        let rest = rest.trim();
        let key = format!("telegram:{sender}:{chat_id}:new:{message_id}");
        return (key, rest.to_string());
    }
    (format!("telegram:{sender}:{chat_id}"), text.to_string())
}

fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if current.chars().count() >= max_chars {
            chunks.push(std::mem::take(&mut current));
        }
        current.push(character);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}
