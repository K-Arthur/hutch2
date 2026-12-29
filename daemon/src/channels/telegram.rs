use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::channel::ChannelState;
use crate::json::Json;

use super::config::TelegramSettings;
use super::identity;
use super::jobs::{self, Incoming};
use super::records::{self, ChannelTarget};
use super::state;
use super::telegram_api::{TelegramApi, TelegramError};
use super::telegram_approval;
use super::telegram_callback;

const TELEGRAM_MAX_CHARS: usize = 4000;

pub struct TelegramWorker {
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: TelegramSettings,
    api: Arc<TelegramApi>,
    offset: i64,
}

pub fn spawn(
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: TelegramSettings,
    token: String,
) -> Vec<JoinHandle<()>> {
    let api = Arc::new(TelegramApi::new(settings.api_base_url.clone(), token));
    let mut handles = Vec::new();
    if let Some(handle) = telegram_approval::spawn(Arc::clone(&state), Arc::clone(&api), &settings)
    {
        handles.push(handle);
    }
    let offset = state::load_json(&app_data, "telegram")
        .get("offset")
        .and_then(Json::as_i64)
        .unwrap_or(0);
    let mut worker = TelegramWorker {
        state,
        app_data,
        settings,
        api,
        offset,
    };
    handles.push(thread::spawn(move || worker.run()));
    handles
}

impl TelegramWorker {
    fn run(&mut self) {
        while !self.stopped() {
            if let Err(error) = self.poll_once() {
                eprintln!(
                    "hutch telegram channel: {}",
                    self.api.redact(&error.message)
                );
                let pause = error
                    .retry_after
                    .map(Duration::from_secs)
                    .unwrap_or(Duration::from_millis(500))
                    .min(Duration::from_secs(60));
                self.pause(pause);
            }
            let state = Arc::clone(&self.state);
            let approval_alerts = self.settings.approval_alerts
                && self.settings.chat_id.is_some()
                && !self.settings.paired_user_id.trim().is_empty();
            let mut send =
                |target: &ChannelTarget, text: &str| self.send_text(&target.chat_id, text);
            if let Err(error) =
                jobs::poll_notifications_with(&state, "telegram", !approval_alerts, &mut send)
            {
                eprintln!("hutch telegram channel: {}", self.api.redact(&error));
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
            thread::sleep(step.min(duration - waited));
            waited += step;
        }
    }

    fn poll_once(&mut self) -> Result<(), TelegramError> {
        let updates = self
            .api
            .get_updates(self.offset, self.settings.poll_timeout_secs)?;
        for update in updates {
            if self.stopped() {
                break;
            }
            if let Err(error) = self.process_update(&update) {
                eprintln!(
                    "hutch telegram channel: {}",
                    self.api.redact(&error.message)
                );
            }
        }
        Ok(())
    }

    fn process_update(&mut self, update: &Json) -> Result<(), TelegramError> {
        let Some(update_id) = update.get("update_id").and_then(Json::as_i64) else {
            return Err(TelegramError::other(
                &self.api,
                "Telegram update has no update_id",
            ));
        };
        if let Some(callback) = update.get("callback_query") {
            if let Err(error) =
                telegram_callback::handle(&self.state, &self.api, &self.settings, callback)
            {
                eprintln!("hutch telegram channel: {}", self.api.redact(&error));
                if let Some(callback_id) = callback.get("id").and_then(Json::as_str) {
                    let _ = self.api.answer_callback_query(
                        callback_id,
                        "That decision could not be recorded. Nothing ran.",
                        true,
                    );
                }
            }
            return self.advance(update_id);
        }
        let Some(message) = update.get("message") else {
            return self.advance(update_id);
        };
        let fields =
            parse_message(message).map_err(|message| TelegramError::other(&self.api, message))?;
        if !identity::telegram_paired(&self.settings.paired_user_id, &fields.sender) {
            return self.refuse_unpaired(
                &fields.sender,
                &fields.chat_id,
                &fields.message_id,
                update_id,
            );
        }
        if fields.chat_type != "private" || !self.authorized_chat(&fields.chat_id) {
            return self.refuse_chat(&fields, update_id);
        }
        self.handle_paired(update_id, fields)
    }

    fn authorized_chat(&self, chat_id: &str) -> bool {
        self.settings
            .chat_id
            .as_deref()
            .is_some_and(|authorized| !authorized.is_empty() && authorized == chat_id)
    }

    fn handle_paired(
        &mut self,
        update_id: i64,
        fields: MessageFields,
    ) -> Result<(), TelegramError> {
        let Some(text) = fields.text else {
            let store = jobs::store_of(&self.state)
                .map_err(|message| TelegramError::other(&self.api, message))?;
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
            )
            .map_err(|message| TelegramError::other(&self.api, message))?;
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
                eprintln!("hutch telegram channel: {}", self.api.redact(&error));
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
    ) -> Result<(), TelegramError> {
        let store = jobs::store_of(&self.state)
            .map_err(|message| TelegramError::other(&self.api, message))?;
        records::record_unpaired(
            &store,
            "telegram",
            sender,
            message_id,
            "sender is not the paired Telegram user",
        )
        .map_err(|message| TelegramError::other(&self.api, message))?;
        self.advance(update_id)?;
        if let Err(error) = self.send_text(chat_id, identity::REFUSAL_UNPAIRED) {
            eprintln!("hutch telegram channel: {}", self.api.redact(&error));
        }
        Ok(())
    }

    fn refuse_chat(&mut self, fields: &MessageFields, update_id: i64) -> Result<(), TelegramError> {
        let store = jobs::store_of(&self.state)
            .map_err(|message| TelegramError::other(&self.api, message))?;
        records::record_refusal(
            &store,
            None,
            "telegram",
            "channel message refused",
            Json::object(vec![
                ("channel", Json::string("telegram")),
                ("sender", Json::string(&fields.sender)),
                ("chat_id", Json::string(&fields.chat_id)),
                ("message_id", Json::string(&fields.message_id)),
                (
                    "detail",
                    Json::string("chat is not the authorized private chat"),
                ),
            ]),
        )
        .map_err(|message| TelegramError::other(&self.api, message))?;
        self.advance(update_id)?;
        if fields.chat_type == "private" {
            let _ = self.send_text(&fields.chat_id, identity::REFUSAL_CHAT);
        }
        Ok(())
    }

    fn advance(&mut self, update_id: i64) -> Result<(), TelegramError> {
        self.offset = update_id + 1;
        let value = Json::object(vec![("offset", Json::from(self.offset))]);
        state::save_json(&self.app_data, "telegram", &value)
            .map_err(|message| TelegramError::other(&self.api, message))
    }

    fn send_text(&self, chat_id: &str, text: &str) -> Result<(), String> {
        for chunk in chunk_text(text, TELEGRAM_MAX_CHARS) {
            self.api
                .send_message(chat_id, &chunk, None)
                .map_err(|error| self.api.redact(&error.message))?;
        }
        Ok(())
    }
}

struct MessageFields {
    sender: String,
    chat_id: String,
    chat_type: String,
    message_id: String,
    text: Option<String>,
}

fn parse_message(message: &Json) -> Result<MessageFields, String> {
    let sender = message
        .get("from")
        .and_then(|from| from.get("id"))
        .and_then(id_string)
        .ok_or_else(|| "Telegram message has no sender id".to_string())?;
    let chat = message
        .get("chat")
        .ok_or_else(|| "Telegram message has no chat".to_string())?;
    let chat_id = chat
        .get("id")
        .and_then(id_string)
        .ok_or_else(|| "Telegram message has no chat id".to_string())?;
    let chat_type = chat
        .get("type")
        .and_then(Json::as_str)
        .ok_or_else(|| "Telegram message has no chat type".to_string())?
        .to_string();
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
        chat_type,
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
