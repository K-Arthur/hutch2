use hutch_daemon::json::Json;

use crate::provider_support::MockRequest;

pub fn sse_chunks(chunks: &[Json]) -> String {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str("data: ");
        body.push_str(&chunk.to_string());
        body.push_str("\n\n");
    }
    body.push_str("data: [DONE]\n\n");
    body
}

pub fn sse_chunk(id: &str, model: &str, delta: Json, finish: Option<&str>) -> Json {
    let mut choice = vec![
        ("index".to_string(), Json::from(0u64)),
        ("delta".to_string(), delta),
    ];
    if let Some(reason) = finish {
        choice.push(("finish_reason".to_string(), Json::string(reason)));
    }
    Json::object(vec![
        ("id", Json::string(id)),
        ("model", Json::string(model)),
        (
            "choices",
            Json::Array(vec![Json::Object(choice.into_iter().collect())]),
        ),
    ])
}

pub fn usage_chunk(id: &str, model: &str, prompt: u64, completion: u64, cached: u64) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("model", Json::string(model)),
        ("choices", Json::Array(Vec::new())),
        (
            "usage",
            Json::object(vec![
                ("prompt_tokens", Json::from(prompt)),
                ("completion_tokens", Json::from(completion)),
                (
                    "prompt_tokens_details",
                    Json::object(vec![("cached_tokens", Json::from(cached))]),
                ),
            ]),
        ),
    ])
}

pub fn json_chat_reply(id: &str, model: &str, content: &str, completion_tokens: u64) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("model", Json::string(model)),
        (
            "choices",
            Json::Array(vec![Json::object(vec![
                (
                    "message",
                    Json::object(vec![
                        ("role", Json::string("assistant")),
                        ("content", Json::string(content)),
                    ]),
                ),
                ("finish_reason", Json::string("stop")),
            ])]),
        ),
        (
            "usage",
            Json::object(vec![
                ("prompt_tokens", Json::from(20u64)),
                ("completion_tokens", Json::from(completion_tokens)),
            ]),
        ),
    ])
}

pub fn request_body(request: &MockRequest) -> Json {
    request.json()
}

pub fn header<'a>(request: &'a MockRequest, name: &str) -> Option<&'a str> {
    request.header(name)
}
