//! The two plan-usage calls the connection check makes: listing the models
//! the plan offers, and an optional one-line test through the Responses API.
//! OpenAI allows only `POST /v1/responses` (stored off, streamed) for plan
//! usage, and counts a call as successful only on `response.completed`.

use crate::json::{self, Json};
use crate::provider::http::{HttpRequest, HttpResponse};
use crate::setup::SetupError;

use super::config::Deps;

pub const USAGE_PAGE: &str = "https://chatgpt.com/settings/usage";
const TEST_PROMPT: &str = "Reply with the single word: ready";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub slug: String,
    pub display_name: String,
}

pub fn models(deps: &Deps, access_token: &str) -> Result<Vec<Model>, SetupError> {
    let response = send(deps, "GET", "/models", access_token, None)?;
    if !(200..300).contains(&response.status) {
        return Err(plan_error(&response));
    }
    let value = json::parse(&response.body)
        .map_err(|_| SetupError::unavailable("provider_rejected", "the model list is not JSON"))?;
    let listed = value
        .get("models")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            SetupError::unavailable("provider_rejected", "the model list has no models")
        })?;
    Ok(listed
        .iter()
        .filter(|model| model.get("visibility").and_then(Json::as_str) == Some("list"))
        .filter_map(|model| {
            let slug = model.get("slug").and_then(Json::as_str)?.to_string();
            let display_name = model
                .get("display_name")
                .and_then(Json::as_str)
                .map_or_else(|| slug.clone(), str::to_string);
            Some(Model { slug, display_name })
        })
        .collect())
}

/// A one-line request on the plan. Returns the model's reply text.
pub fn test(deps: &Deps, access_token: &str, model: &str) -> Result<String, SetupError> {
    let body = Json::object(vec![
        ("model", Json::string(model)),
        (
            "input",
            Json::array(vec![Json::object(vec![
                ("role", Json::string("user")),
                (
                    "content",
                    Json::array(vec![Json::object(vec![
                        ("type", Json::string("input_text")),
                        ("text", Json::string(TEST_PROMPT)),
                    ])]),
                ),
            ])]),
        ),
        ("store", Json::Bool(false)),
        ("stream", Json::Bool(true)),
    ]);
    let response = send(
        deps,
        "POST",
        "/responses",
        access_token,
        Some(body.to_string()),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(plan_error(&response));
    }
    read_stream(&response.body)
}

fn send(
    deps: &Deps,
    method: &str,
    path: &str,
    access_token: &str,
    body: Option<String>,
) -> Result<HttpResponse, SetupError> {
    let mut headers = vec![
        (
            "Authorization".to_string(),
            format!("Bearer {access_token}"),
        ),
        (
            "Accept".to_string(),
            if body.is_some() {
                "text/event-stream"
            } else {
                "application/json"
            }
            .to_string(),
        ),
    ];
    if body.is_some() {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    deps.transport
        .send(&HttpRequest {
            method: method.to_string(),
            url: format!("{}{path}", deps.endpoints.api_base),
            headers,
            body,
        })
        .map_err(|error| {
            SetupError::unavailable(
                "provider_unavailable",
                format!("cannot reach OpenAI: {error}"),
            )
        })
}

/// Reads a Responses event stream; only `response.completed` is success.
fn read_stream(body: &str) -> Result<String, SetupError> {
    let mut text = String::new();
    for line in body.lines() {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        let Ok(event) = json::parse(data) else {
            continue;
        };
        match event.get("type").and_then(Json::as_str) {
            Some("response.output_text.delta") => {
                text.push_str(
                    event
                        .get("delta")
                        .and_then(Json::as_str)
                        .unwrap_or_default(),
                );
            }
            Some("response.completed") => return Ok(text),
            Some("response.failed" | "response.incomplete" | "error") => {
                return Err(SetupError::unavailable(
                    "test_failed",
                    format!("the test request ended with {}", stream_code(&event)),
                ));
            }
            _ => {}
        }
    }
    Err(SetupError::unavailable(
        "test_failed",
        "the test request ended before the response completed",
    ))
}

fn stream_code(event: &Json) -> String {
    let error = event
        .get("response")
        .and_then(|response| response.get("error"))
        .or_else(|| event.get("error"));
    error
        .and_then(|error| error.get("code"))
        .or_else(|| event.get("code"))
        .and_then(Json::as_str)
        .map_or_else(
            || {
                event
                    .get("type")
                    .and_then(Json::as_str)
                    .unwrap_or("an error")
                    .to_string()
            },
            str::to_string,
        )
}

/// Maps OpenAI's plan-usage error codes to what Hutch tells the person.
pub fn plan_error(response: &HttpResponse) -> SetupError {
    let code = provider_code(&response.body);
    let (ours, status, message): (&'static str, u16, String) = match code.as_deref() {
        Some("subscription_sharing_user_not_eligible") => (
            "plan_not_eligible",
            403,
            "this ChatGPT account's plan does not include usage in other apps".to_string(),
        ),
        Some("subscription_sharing_usage_limit_exceeded") => (
            "plan_usage_limit",
            429,
            format!("the plan's usage limit is reached for now; see {USAGE_PAGE}"),
        ),
        Some(
            "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable",
        ) => (
            "plan_usage_unavailable",
            503,
            "ChatGPT plan usage is unavailable right now; try again later".to_string(),
        ),
        Some("subscription_sharing_unsupported_capability") => (
            "unsupported_request",
            400,
            "the request used a capability plan usage does not support".to_string(),
        ),
        Some("subscription_sharing_route_not_supported") => (
            "route_not_supported",
            403,
            "plan usage does not support this API route".to_string(),
        ),
        Some(
            "subscription_sharing_invalid_user"
            | "chatpass_v2_scope_not_authorized"
            | "chatpass_v2_invalid_authorization_context",
        ) => (
            "sign_in_required",
            401,
            "OpenAI no longer accepts this sign-in for plan usage; sign in again".to_string(),
        ),
        _ if response.status == 401 => (
            "sign_in_required",
            401,
            "OpenAI did not accept the access token; sign in again".to_string(),
        ),
        _ => (
            "provider_rejected",
            502,
            "OpenAI refused the request".to_string(),
        ),
    };
    let shown = code.unwrap_or_else(|| "no error code".to_string());
    SetupError::new(
        ours,
        status,
        format!("{message} (HTTP {}, {shown})", response.status),
    )
}

fn provider_code(body: &str) -> Option<String> {
    let value = json::parse(body).ok()?;
    let from_error = value.get("error").and_then(|error| match error {
        Json::String(code) => Some(code.clone()),
        object => object
            .get("code")
            .and_then(Json::as_str)
            .map(str::to_string),
    });
    from_error.or_else(|| {
        let detail = value.get("detail")?;
        detail
            .as_str()
            .or_else(|| detail.get("code").and_then(Json::as_str))
            .map(str::to_string)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_completed_stream_counts_as_success() {
        let done = "event: response.output_text.delta\n\
            data: {\"type\":\"response.output_text.delta\",\"delta\":\"rea\"}\n\n\
            data: {\"type\":\"response.output_text.delta\",\"delta\":\"dy\"}\n\n\
            data: {\"type\":\"response.completed\",\"response\":{}}\n\n";
        assert_eq!(read_stream(done).expect("completed"), "ready");
        let cut = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"rea\"}\n\n";
        assert_eq!(read_stream(cut).expect_err("cut").code, "test_failed");
        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"server_error\"}}}\n";
        let error = read_stream(failed).expect_err("failed");
        assert!(error.message.contains("server_error"));
    }

    #[test]
    fn plan_errors_map_from_both_body_shapes() {
        let limit = HttpResponse {
            status: 429,
            body: r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}"#.to_string(),
        };
        let error = plan_error(&limit);
        assert_eq!((error.code, error.status), ("plan_usage_limit", 429));
        assert!(error.message.contains(USAGE_PAGE));
        let admission = HttpResponse {
            status: 403,
            body: r#"{"detail":"subscription_sharing_user_not_eligible"}"#.to_string(),
        };
        assert_eq!(plan_error(&admission).code, "plan_not_eligible");
        let bare = HttpResponse {
            status: 401,
            body: String::new(),
        };
        assert_eq!(plan_error(&bare).code, "sign_in_required");
    }
}
