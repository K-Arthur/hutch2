//! C1 channel calls used by the mobile shell.
//!
//! Every call reuses the loopback-only transport in [`daemon_client`] and the
//! bearer token from secure storage. Failures keep the contract's stable
//! problem code so the UI can render a designed state instead of a raw error.

use serde_json::{Value, json};

use crate::daemon_client::{self, DaemonAddress, Response};

const MAX_RUN_LIMIT: u32 = 200;
const MAX_PROMPT_CHARS: usize = 8000;

/// One validated connection to the paired daemon's channel.
#[derive(Clone, Debug)]
pub struct Api {
    base_url: String,
    token: String,
}

/// Normalised failure kinds the shell maps to designed states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    Unreachable(String),
    Problem {
        status: u16,
        code: String,
        message: String,
    },
}

impl ApiError {
    /// Stable problem code, or `unreachable` for transport failures.
    pub fn code(&self) -> &str {
        match self {
            ApiError::Unreachable(_) => "unreachable",
            ApiError::Problem { code, .. } => code,
        }
    }

    /// Short display text; the UI maps codes before showing any wording.
    pub fn message(&self) -> String {
        match self {
            ApiError::Unreachable(detail) => detail.clone(),
            ApiError::Problem { message, .. } => message.clone(),
        }
    }

    /// The string Tauri commands return to the webview.
    pub fn into_command_string(self) -> String {
        format!("{}:{}", self.code(), self.message())
    }
}

impl Api {
    /// Build an API handle after validating the loopback URL and token.
    pub fn new(base_url: &str, token: &str) -> Result<Self, String> {
        DaemonAddress::parse(base_url)?;
        let token = token.trim();
        if token.is_empty() || token.chars().any(char::is_control) {
            return Err("the channel token is missing".to_string());
        }
        Ok(Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            token: token.to_string(),
        })
    }

    /// List configured bots plus the implicit main bot from `GET /v1/bots`.
    pub fn bots(&self) -> Result<Value, ApiError> {
        self.get("/v1/bots")
    }

    /// List public runs, newest first, clamped to the contract's 1..=200.
    pub fn runs(&self, limit: Option<u32>) -> Result<Value, ApiError> {
        let limit = limit.unwrap_or(50).clamp(1, MAX_RUN_LIMIT);
        self.get(&format!("/v1/runs?limit={limit}"))
    }

    /// Read one run's joined detail (run view, records, tool calls, cursor).
    pub fn run_detail(&self, run_id: &str) -> Result<Value, ApiError> {
        validate_run_id(run_id)?;
        self.get(&format!("/v1/runs/{run_id}/detail"))
    }

    /// Read the supervisor status for the Computer tab.
    pub fn daemon_status(&self) -> Result<Value, ApiError> {
        self.get("/v1/daemon/status")
    }

    /// Read one approval record for the in-app approval sheet.
    pub fn approval(&self, approval_id: &str) -> Result<Value, ApiError> {
        if !valid_identifier(approval_id, 128) {
            return Err(invalid("the approval id is malformed"));
        }
        self.get(&format!("/v1/approvals/{approval_id}"))
    }

    /// Mint one proof approval for the paired practice gate. It has no run.
    pub fn practice_approval(&self, summary: &str) -> Result<Value, ApiError> {
        let text = summary.trim();
        if text.is_empty() || text.chars().count() > 200 || text.contains('\0') {
            return Err(invalid("the practice summary is malformed"));
        }
        let key = daemon_client::new_idempotency_key("mobile-practice");
        let body = json!({"summary": text});
        self.request(
            "POST",
            "/v1/push/test",
            &[("Idempotency-Key", &key)],
            Some(&body),
        )
    }

    /// Fetch the redacted PNG of a computer approval from the paired computer.
    pub fn approval_screenshot(&self, approval_id: &str) -> Result<Vec<u8>, ApiError> {
        super::c1_picture::approval_screenshot(&self.base_url, &self.token, approval_id)
    }

    /// Send one prompt as a new run via `POST /v1/runs`.
    pub fn send_message(&self, bot_id: &str, prompt: &str) -> Result<Value, ApiError> {
        let key = daemon_client::new_idempotency_key("mobile-send");
        self.send_message_keyed(bot_id, prompt, &key)
    }

    /// Send one prompt with an outbox-supplied stable idempotency key.
    pub fn send_message_keyed(
        &self,
        bot_id: &str,
        prompt: &str,
        key: &str,
    ) -> Result<Value, ApiError> {
        let prompt = validate_send(bot_id, prompt)?;
        let body = json!({"prompt": prompt, "bot_id": bot_id});
        self.request(
            "POST",
            "/v1/runs",
            &[("Idempotency-Key", key), ("X-Hutch-Client", "android")],
            Some(&body),
        )
    }

    /// Request cancellation; the run ends only on its terminal record.
    pub fn cancel(&self, run_id: &str) -> Result<Value, ApiError> {
        let key = daemon_client::new_idempotency_key("mobile-cancel");
        self.cancel_keyed(run_id, &key)
    }

    /// Request cancellation with an outbox-supplied stable idempotency key.
    pub fn cancel_keyed(&self, run_id: &str, key: &str) -> Result<Value, ApiError> {
        validate_run_id(run_id)?;
        self.request(
            "POST",
            &format!("/v1/runs/{run_id}/cancel"),
            &[("Idempotency-Key", key), ("X-Hutch-Client", "android")],
            Some(&json!({})),
        )
    }

    /// Remove this phone from the daemon's paired device registry.
    pub fn unpair(&self, device_id: &str) -> Result<Value, ApiError> {
        if !valid_identifier(device_id, 80) {
            return Err(invalid("the paired device id is malformed"));
        }
        self.request(
            "DELETE",
            &format!("/v1/pairing/devices/{device_id}"),
            &[],
            None,
        )
    }

    fn get(&self, path: &str) -> Result<Value, ApiError> {
        self.request("GET", path, &[], None)
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        let response =
            daemon_client::request(&self.base_url, method, path, &self.token, headers, body)
                .map_err(ApiError::Unreachable)?;
        interpret(response)
    }
}

/// Map an HTTP response into a value or a contract problem.
pub fn interpret(response: Response) -> Result<Value, ApiError> {
    if (200..300).contains(&response.status) {
        return Ok(response.body);
    }
    let code = response
        .body
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("http_error");
    let message = response
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("the daemon refused the request");
    Err(ApiError::Problem {
        status: response.status,
        code: code.to_string(),
        message: message.to_string(),
    })
}

pub(crate) fn invalid(message: &str) -> ApiError {
    ApiError::Problem {
        status: 0,
        code: "invalid_request".to_string(),
        message: message.to_string(),
    }
}

pub(crate) fn validate_run_id(run_id: &str) -> Result<(), ApiError> {
    if valid_identifier(run_id, 128) {
        Ok(())
    } else {
        Err(invalid("the run id is malformed"))
    }
}

/// Validate and normalise one outbound message before it enters the outbox.
pub(crate) fn validate_send(bot_id: &str, prompt: &str) -> Result<String, ApiError> {
    if !valid_identifier(bot_id, 80) {
        return Err(invalid("the bot id is malformed"));
    }
    validate_prompt(prompt)
}

fn validate_prompt(prompt: &str) -> Result<String, ApiError> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return Err(invalid("write a message first"));
    }
    if trimmed.chars().count() > MAX_PROMPT_CHARS || trimmed.contains('\0') {
        return Err(invalid("the message is too long"));
    }
    Ok(trimmed.to_string())
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(response: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 4096];
            let read = socket.read(&mut buffer).expect("read");
            socket.write_all(response.as_bytes()).expect("write");
            String::from_utf8_lossy(&buffer[..read]).to_string()
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    #[test]
    fn send_message_sets_headers_and_body() {
        let body = r#"{"id":"run-1","state":"starting"}"#;
        // Leak the response so it has a static lifetime for the thread seam.
        let response: &'static str = Box::leak(ok(body).into_boxed_str());
        let (base, server) = serve_once(response);
        let api = Api::new(&base, "secret-token").expect("api");
        let value = api.send_message("default", "  hello  ").expect("send");
        assert_eq!(value["id"], "run-1");
        let request = server.join().expect("server");
        assert!(request.starts_with("POST /v1/runs HTTP/1.1\r\n"));
        assert!(request.contains("Authorization: Bearer secret-token\r\n"));
        assert!(request.contains("Idempotency-Key: mobile-send-"));
        assert!(request.contains("X-Hutch-Client: android\r\n"));
        assert!(request.ends_with(r#"{"bot_id":"default","prompt":"hello"}"#));
    }

    #[test]
    fn problem_responses_keep_their_code() {
        let body =
            r#"{"code":"run_active","message":"run run-1 is still active","retryable":false}"#;
        let response = format!(
            "HTTP/1.1 409 Conflict\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let error = interpret(Response {
            status: 409,
            body: serde_json::from_str(body).expect("json"),
        });
        assert_eq!(error.unwrap_err().code(), "run_active");
        let _ = response;
    }

    #[test]
    fn unreachable_errors_are_distinct_from_problems() {
        let api = Api::new("http://127.0.0.1:1", "token").expect("api");
        let error = api.bots().expect_err("connection refused");
        assert_eq!(error.code(), "unreachable");
        assert!(error.into_command_string().starts_with("unreachable:"));
    }

    #[test]
    fn reads_detail_and_removes_the_device() {
        let detail = r#"{"run":{"id":"run-1"},"events":[]}"#;
        let response: &'static str = Box::leak(ok(detail).into_boxed_str());
        let (base, server) = serve_once(response);
        let api = Api::new(&base, "token").expect("api");
        let value = api.run_detail("run-1").expect("detail");
        assert_eq!(value["run"]["id"], "run-1");
        let request = server.join().expect("server");
        assert!(request.starts_with("GET /v1/runs/run-1/detail HTTP/1.1\r\n"));

        let removed = r#"{"id":"dev-1","removed":true}"#;
        let response: &'static str = Box::leak(ok(removed).into_boxed_str());
        let (base, server) = serve_once(response);
        let api = Api::new(&base, "token").expect("api");
        let value = api.unpair("dev-1").expect("unpair");
        assert_eq!(value["removed"], true);
        let request = server.join().expect("server");
        assert!(request.starts_with("DELETE /v1/pairing/devices/dev-1 HTTP/1.1\r\n"));
    }

    #[test]
    fn validation_refuses_bad_ids_and_prompts() {
        let api = Api::new("http://127.0.0.1:8787", "token").expect("api");
        assert_eq!(
            api.run_detail("run-1?x").unwrap_err().code(),
            "invalid_request"
        );
        assert_eq!(
            api.send_message("default", "   ").unwrap_err().code(),
            "invalid_request"
        );
        assert_eq!(
            api.send_message("../bot", "hi").unwrap_err().code(),
            "invalid_request"
        );
        assert_eq!(
            api.send_message("default", &"x".repeat(MAX_PROMPT_CHARS + 1))
                .unwrap_err()
                .code(),
            "invalid_request"
        );
        assert!(Api::new("http://10.0.0.2:8787", "token").is_err());
        assert!(Api::new("http://127.0.0.1:8787", " ").is_err());
    }
}
