//! Minimal Telegram Bot API client for the channel worker.
//!
//! Every error and description passes through `redact` before it reaches a
//! log line or caller, because the request URL embeds the bot token.

use std::fmt;

use crate::json::{self, Json};
use crate::provider::{HttpRequest, HttpTransport, SystemHttp};

const TELEGRAM_HTTP_TIMEOUT_ERROR: &str = "Telegram request failed";

#[derive(Clone, Debug)]
pub struct TelegramError {
    pub message: String,
    pub retry_after: Option<u64>,
}

impl TelegramError {
    pub fn other(api: &TelegramApi, message: impl Into<String>) -> Self {
        Self {
            message: api.redact(&message.into()),
            retry_after: None,
        }
    }

    fn transport(api: &TelegramApi, method: &str, error: &str) -> Self {
        Self {
            message: api.redact(&format!("{method} request failed: {error}")),
            retry_after: None,
        }
    }

    fn api(api: &TelegramApi, method: &str, status: u16, body: &Json) -> Self {
        let description = body
            .get("description")
            .and_then(Json::as_str)
            .unwrap_or(TELEGRAM_HTTP_TIMEOUT_ERROR);
        let retry_after = body
            .get("parameters")
            .and_then(|parameters| parameters.get("retry_after"))
            .and_then(Json::as_u64);
        Self {
            message: api.redact(&format!("{method} failed (HTTP {status}): {description}")),
            retry_after,
        }
    }
}

impl fmt::Display for TelegramError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

pub struct TelegramApi {
    base_url: String,
    token: String,
    http: SystemHttp,
}

impl TelegramApi {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            token: token.into(),
            http: SystemHttp,
        }
    }

    pub fn redact(&self, message: &str) -> String {
        if self.token.is_empty() {
            return message.to_string();
        }
        message.replace(&self.token, "<redacted>")
    }

    fn url(&self, method: &str, query: &str) -> String {
        let base = self.base_url.trim_end_matches('/');
        if query.is_empty() {
            format!("{base}/bot{}/{method}", self.token)
        } else {
            format!("{base}/bot{}/{method}?{query}", self.token)
        }
    }

    fn call(&self, method: &str, query: &str, body: Option<&Json>) -> Result<Json, TelegramError> {
        let request = HttpRequest {
            method: if body.is_some() { "POST" } else { "GET" }.to_string(),
            url: self.url(method, query),
            headers: body
                .map(|_| vec![("Content-Type".to_string(), "application/json".to_string())])
                .unwrap_or_default(),
            body: body.map(Json::to_string),
        };
        let response = self
            .http
            .send(&request)
            .map_err(|error| TelegramError::transport(self, method, &error))?;
        let value = json::parse(&response.body).map_err(|error| TelegramError {
            message: self.redact(&format!("{method} returned invalid JSON: {error}")),
            retry_after: None,
        })?;
        if response.status != 200 || value.get("ok").and_then(Json::as_bool) != Some(true) {
            return Err(TelegramError::api(self, method, response.status, &value));
        }
        Ok(value)
    }

    pub fn get_updates(&self, offset: i64, timeout_secs: u64) -> Result<Vec<Json>, TelegramError> {
        let query = format!("offset={offset}&timeout={timeout_secs}");
        let value = self.call("getUpdates", &query, None)?;
        Ok(value
            .get("result")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default())
    }

    pub fn send_message(
        &self,
        chat_id: &str,
        text: &str,
        reply_markup: Option<&Json>,
    ) -> Result<Json, TelegramError> {
        let mut entries = vec![
            ("chat_id", Json::String(chat_id.to_string())),
            ("text", Json::String(text.to_string())),
        ];
        if let Some(markup) = reply_markup {
            entries.push(("reply_markup", markup.clone()));
        }
        let body = Json::object(entries);
        let value = self.call("sendMessage", "", Some(&body))?;
        value.get("result").cloned().ok_or_else(|| TelegramError {
            message: "sendMessage returned no result".to_string(),
            retry_after: None,
        })
    }

    pub fn answer_callback_query(
        &self,
        callback_id: &str,
        text: &str,
        alert: bool,
    ) -> Result<(), TelegramError> {
        let body = Json::object(vec![
            ("callback_query_id", Json::String(callback_id.to_string())),
            ("text", Json::String(text.to_string())),
            ("show_alert", Json::from(alert)),
        ]);
        self.call("answerCallbackQuery", "", Some(&body))?;
        Ok(())
    }

    pub fn edit_message_text(
        &self,
        chat_id: &str,
        message_id: &str,
        text: &str,
    ) -> Result<(), TelegramError> {
        let message_id = message_id
            .parse::<i64>()
            .map(Json::Int)
            .unwrap_or_else(|_| Json::String(message_id.to_string()));
        let body = Json::object(vec![
            ("chat_id", Json::String(chat_id.to_string())),
            ("message_id", message_id),
            ("text", Json::String(text.to_string())),
            (
                "reply_markup",
                Json::object(vec![("inline_keyboard", Json::Array(Vec::new()))]),
            ),
        ]);
        match self.call("editMessageText", "", Some(&body)) {
            Ok(_) => Ok(()),
            Err(error) if error.message.contains("message is not modified") => Ok(()),
            Err(error) => Err(error),
        }
    }
}
