use hutch_daemon::json::Json;

pub fn message(role: &str, content: &str) -> Json {
    Json::object(vec![
        ("role", Json::string(role)),
        ("content", Json::string(content)),
    ])
}

fn tool_call_message(index: usize) -> Json {
    Json::object(vec![
        ("role", Json::string("assistant")),
        (
            "content",
            Json::string(format!("STEP-{index} plan for context")),
        ),
        (
            "tool_calls",
            Json::Array(vec![Json::object(vec![
                ("id", Json::string(format!("call-{index}"))),
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string("shell")),
                        ("arguments", Json::string(r#"{"command":"run"}"#)),
                    ]),
                ),
            ])]),
        ),
    ])
}

fn approval_pair() -> [Json; 2] {
    let call = Json::object(vec![
        ("role", Json::string("assistant")),
        ("content", Json::string("approval request pending")),
        (
            "tool_calls",
            Json::Array(vec![Json::object(vec![
                ("id", Json::string("approval-call")),
                ("type", Json::string("function")),
                (
                    "function",
                    Json::object(vec![
                        ("name", Json::string("shell")),
                        ("arguments", Json::string(r#"{"approval_id":"approval-1"}"#)),
                    ]),
                ),
            ])]),
        ),
    ]);
    let result = Json::object(vec![
        ("role", Json::string("tool")),
        ("tool_call_id", Json::string("approval-call")),
        ("name", Json::string("shell")),
        (
            "content",
            Json::string(
                r#"{"event":"approval.decided","approval_id":"approval-1","decision":"approve_once","outcome":"approved"}"#,
            ),
        ),
    ]);
    [call, result]
}

pub fn long_history(exchanges: usize, output_bytes: usize) -> Vec<Json> {
    let mut messages = vec![
        message("system", "You are Hutch. Standing rules: never delete."),
        message("user", "TASK: finish the context management slice."),
    ];
    for index in 0..exchanges {
        if index == 1 {
            messages.extend(approval_pair());
        }
        messages.push(tool_call_message(index));
        let content = format!(
            "OUTPUT-{index}-START\n{}\nOUTPUT-{index}-END",
            "x".repeat(output_bytes)
        );
        messages.push(Json::object(vec![
            ("role", Json::string("tool")),
            ("tool_call_id", Json::string(format!("call-{index}"))),
            ("name", Json::string("shell")),
            ("content", Json::string(content)),
        ]));
    }
    messages
}

pub fn body_with(messages: Vec<Json>) -> Json {
    Json::object(vec![
        ("model", Json::string("ignored")),
        ("messages", Json::Array(messages)),
        ("stream", Json::from(false)),
    ])
}
