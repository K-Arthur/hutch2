use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::json::Json;
use crate::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use crate::provider::request::{self, AttemptError, FallbackTrigger};
use crate::provider::types::ProviderInfo;

use super::answer::{self, CompletedResponse};

pub struct ResponsesStream<'a> {
    provider: &'a ProviderInfo,
    emit: &'a mut dyn FnMut(&[u8]) -> Result<(), String>,
    emitted: &'a Cell<bool>,
    cancel: Option<Arc<AtomicBool>>,
    buffer: String,
    event_name: String,
    id: String,
    model: String,
    streamed_content: bool,
    completed: Option<CompletedResponse>,
    error: Option<String>,
}

impl<'a> ResponsesStream<'a> {
    pub fn new(
        provider: &'a ProviderInfo,
        emit: &'a mut dyn FnMut(&[u8]) -> Result<(), String>,
        emitted: &'a Cell<bool>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Self {
        Self {
            provider,
            emit,
            emitted,
            cancel,
            buffer: String::new(),
            event_name: String::new(),
            id: String::new(),
            model: String::new(),
            streamed_content: false,
            completed: None,
            error: None,
        }
    }

    pub fn on_event(&mut self, status: Option<u16>, bytes: &[u8]) {
        if self.error.is_some() {
            return;
        }
        if let Some(status) = status {
            if !(200..300).contains(&status) {
                self.error = Some(format!("provider returned HTTP {status}"));
            }
            return;
        }
        if bytes.is_empty() {
            return;
        }
        if self.cancelled() {
            self.error = Some("cancelled".to_string());
            return;
        }
        self.buffer.extend(String::from_utf8_lossy(bytes).chars());
        while let Some(position) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=position).collect();
            self.process_line(line.trim_end_matches(['\r', '\n']));
            if self.error.is_some() {
                return;
            }
        }
    }

    fn process_line(&mut self, line: &str) {
        if let Some(name) = line.strip_prefix("event:") {
            self.event_name = name.trim().to_string();
            return;
        }
        let Some(payload) = line.strip_prefix("data:") else {
            return;
        };
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            return;
        }
        let Ok(value) = crate::json::parse(payload) else {
            self.error = Some("responses stream chunk is not JSON".to_string());
            return;
        };
        self.handle_event(&value);
    }

    fn handle_event(&mut self, value: &Json) {
        let kind = value
            .get("type")
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| (!self.event_name.is_empty()).then(|| self.event_name.clone()))
            .unwrap_or_default();
        if let Some(response) = value.get("response") {
            self.capture_identity(response);
        } else if kind == "response.created" || kind == "response.in_progress" {
            self.capture_identity(value);
        }
        match kind.as_str() {
            "response.created" | "response.in_progress" => {}
            "response.output_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(Json::as_str)
                    && !delta.is_empty()
                {
                    self.streamed_content = true;
                    let chunk = answer::content_chunk(&self.id, &self.model, delta);
                    self.send(chunk.as_bytes());
                }
            }
            "response.reasoning_summary_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(Json::as_str)
                    && !delta.is_empty()
                {
                    let chunk = answer::reasoning_chunk(&self.id, &self.model, delta);
                    self.send(chunk.as_bytes());
                }
            }
            "response.completed" => self.complete(value.get("response").unwrap_or(value)),
            "response.failed" => {
                let response = value.get("response").unwrap_or(value);
                self.error = Some(answer::failed_message(response));
            }
            "response.incomplete" => {
                let response = value.get("response").unwrap_or(value);
                self.error = Some(answer::incomplete_message(response));
            }
            "error" => {
                let message = value
                    .get("error")
                    .and_then(|error| {
                        error
                            .get("message")
                            .and_then(Json::as_str)
                            .or_else(|| error.as_str())
                    })
                    .or_else(|| value.get("message").and_then(Json::as_str))
                    .unwrap_or("unknown provider error");
                self.error = Some(format!("responses API error: {message}"));
            }
            _ => {}
        }
    }

    fn complete(&mut self, response: &Json) {
        self.capture_identity(response);
        let completed = match answer::from_response(response, self.provider, true) {
            Ok(completed) => completed,
            Err(message) => {
                self.error = Some(message);
                return;
            }
        };
        if self.id.is_empty() {
            self.id = completed.answer.generation_id.clone().unwrap_or_default();
        }
        if self.model.is_empty() {
            self.model = completed.answer.model.clone();
        }
        if !self.streamed_content && !completed.answer.content.is_empty() {
            let chunk = answer::content_chunk(&self.id, &self.model, &completed.answer.content);
            self.send(chunk.as_bytes());
        }
        if !completed.answer.tool_calls.is_empty() {
            let chunk = answer::tool_calls_chunk(&self.id, &self.model, &completed.answer);
            self.send(chunk.as_bytes());
        }
        let finish = completed.answer.finish_reason.as_deref().unwrap_or("stop");
        let chunk = answer::finish_chunk(&self.id, &self.model, finish);
        self.send(chunk.as_bytes());
        if completed.usage_present {
            let chunk = answer::usage_chunk(&self.id, &self.model, &completed.answer);
            self.send(chunk.as_bytes());
        }
        self.send(answer::DONE.as_bytes());
        self.emitted.set(true);
        self.completed = Some(completed);
    }

    fn capture_identity(&mut self, response: &Json) {
        if let Some(id) = response.get("id").and_then(Json::as_str)
            && !id.is_empty()
        {
            self.id = id.to_string();
        }
        if let Some(model) = response.get("model").and_then(Json::as_str)
            && !model.is_empty()
        {
            self.model = model.to_string();
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        if self.error.is_some() || bytes.is_empty() {
            return;
        }
        if self.cancelled() {
            self.error = Some("cancelled".to_string());
            return;
        }
        self.emitted.set(true);
        if let Err(error) = (self.emit)(bytes) {
            self.error = Some(error);
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    pub fn response_id(&self) -> Option<&str> {
        (!self.id.is_empty()).then_some(self.id.as_str())
    }

    pub fn was_cancelled(&self) -> bool {
        self.error.as_deref() == Some("cancelled") || (self.completed.is_none() && self.cancelled())
    }

    pub fn finish(self) -> Result<CompletedResponse, String> {
        if let Some(error) = self.error {
            return Err(error);
        }
        self.completed
            .ok_or_else(|| "responses stream ended before response.completed".to_string())
    }
}

pub fn send_stream(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
    request: &HttpRequest,
    cancel: Option<Arc<AtomicBool>>,
    emitted: &Cell<bool>,
    emit: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<CompletedResponse, AttemptError> {
    let outage = |message: String| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message,
        retry_after_seconds: None,
    };
    let mut parser = ResponsesStream::new(provider, emit, emitted, cancel);
    let outcome = {
        let mut on_event = |status: Option<u16>, bytes: &[u8]| {
            parser.on_event(status, bytes);
        };
        transport.send_stream(request, &mut on_event)
    };
    let response: HttpResponse = outcome.map_err(outage)?;
    if !(200..300).contains(&response.status) {
        return Err(request::http_error(response.status, &response.body));
    }
    if parser.was_cancelled()
        && let Some(id) = parser.response_id()
    {
        best_effort_cancel(provider, transport, &request.headers, id);
    }
    parser.finish().map_err(|message| AttemptError {
        trigger: None,
        billing: false,
        message,
        retry_after_seconds: None,
    })
}

fn best_effort_cancel(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
    original_headers: &[(String, String)],
    response_id: &str,
) {
    let mut headers: Vec<(String, String)> = original_headers
        .iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("accept"))
        .cloned()
        .collect();
    headers.push(("Accept".to_string(), "application/json".to_string()));
    let request = HttpRequest {
        method: "POST".to_string(),
        url: crate::provider::metadata::join_url(
            &provider.api_base,
            &format!("responses/{response_id}/cancel"),
        ),
        headers,
        body: Some("{}".to_string()),
    };
    let _ = transport.send(&request);
}

pub fn send_json(
    provider: &ProviderInfo,
    transport: &dyn HttpTransport,
    request: &HttpRequest,
) -> Result<CompletedResponse, AttemptError> {
    let response = transport.send(request).map_err(|message| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message,
        retry_after_seconds: None,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(request::http_error(response.status, &response.body));
    }
    let value = crate::json::parse(&response.body).map_err(|error| AttemptError {
        trigger: Some(FallbackTrigger::Outage),
        billing: false,
        message: format!("responses API body is not JSON: {error}"),
        retry_after_seconds: None,
    })?;
    answer::from_response(&value, provider, false).map_err(|message| AttemptError {
        trigger: None,
        billing: false,
        message,
        retry_after_seconds: None,
    })
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
