use crate::json::Json;
use crate::store::{RunStart, Store, Total};

use super::super::document::Counts;
use super::super::{ExportFormat, SessionInfo, export, markdown};
use super::support::*;

const TRICKY: &str = "Line with </details> and <script>alert(1)</script>\r\nNUL:\u{0} end";

fn tricky_prompt() -> String {
    format!("Prompt with ```` & <style> {TRICKY}")
}

fn seed_tricky_run(store: &Store) {
    store
        .start_run(RunStart {
            run_id: "run-3".to_string(),
            session_id: Some("session-c".to_string()),
            prompt: tricky_prompt(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "openrouter".to_string(),
            model: "vendor/model".to_string(),
            routing_chain: vec![],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-24T00:00:00Z".to_string(),
        })
        .expect("start");
    end_run(store, "run-3", TRICKY);
}

#[test]
fn markdown_covers_turns_tools_approvals_budget_and_escapes_html() {
    let dir = TempDir::new("markdown");
    let store = open(&dir);
    seeded_session(&store);
    seed_tricky_run(&store);
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let req = request(
        ExportFormat::Markdown,
        &["run-1", "run-2", "run-3"],
        "Desk | notes",
    );
    let outcome = export(
        &store,
        None,
        &scrubber,
        &req,
        Some(0.5),
        "2026-12-24T01:02:03Z",
    )
    .expect("export");
    let md = outcome.content;
    assert!(md.contains("hutch_export_version: \"1.0.0\""));
    assert!(md.contains("session_title: \"Desk | notes\""));
    assert!(md.contains("# Desk \\| notes"));
    assert!(md.contains("## Run 1 — run-1"));
    assert!(md.contains("## Run 2 — run-2"));
    assert!(md.contains("## Run 3 — run-3"));
    assert!(md.contains("### You"));
    assert!(md.contains("### Hutch"));
    assert!(md.contains("Tool: shell — completed"));
    assert!(md.contains("**Input**"));
    assert!(md.contains("```json"));
    assert!(md.contains("_(truncated in record)_"));
    assert!(
        md.contains("Approval: execute/shell — command:echo &quot;hi&quot; (approve_once)"),
        "approval summary missing: {md}"
    );
    assert!(md.contains("| 1 | vendor/model | openrouter | 15 | 15 | 0 | $0.00002 | priced |"));
    assert!(md.contains("### Working turns"));
    assert!(md.contains("<summary>Turn 1 — completed, not verified</summary>"));
    assert!(md.contains("#### Verification — attempt 1, step 1: failed"));
    assert!(md.contains("### Other records"));
    assert!(md.contains("run.interrupted — run_seq"));
    assert!(md.contains("### Unmapped records"));
    assert!(md.contains("hutch:legacy — legacy record"));
    assert!(md.contains("Line with &lt;/details> and &lt;script>alert(1)&lt;/script>"));
    assert!(md.contains("NUL:\u{fffd} end"));
    assert!(!md.contains('\r'));
    assert!(md.contains("```rust\nfn main() {}\n```"));
    assert!(md.contains("````"));
}

#[test]
fn unknown_cost_is_never_rendered_as_zero() {
    let dir = TempDir::new("unknown");
    let store = open(&dir);
    start(&store, "run-unknown", "s", "prompt");
    unknown_cost_tick(&store, "run-unknown");
    end_run(&store, "run-unknown", "answer");
    let scrubber = scrubber(&dir, FakeCredentials::new());
    let req = request(ExportFormat::Markdown, &["run-unknown"], "Unknown cost");
    let outcome =
        export(&store, None, &scrubber, &req, None, "2026-12-24T01:02:03Z").expect("export");
    assert!(outcome.content.contains("- **Cost:** unknown"));
    assert!(outcome.content.contains("| Total cost | unknown |"));
    assert!(outcome.content.contains("| unknown | unpriced |"));
    assert!(!outcome.content.contains("$0"));
}

fn event(kind: &str, payload: Json) -> Json {
    Json::object(vec![
        ("type", Json::string(kind)),
        ("run_seq", Json::from(4)),
        ("store_seq", Json::from(40)),
        ("payload", payload),
    ])
}

fn structured_events() -> Vec<Json> {
    vec![
        event(
            "policy.decision",
            Json::object(vec![(
                "decision",
                Json::object(vec![
                    ("decision", Json::string("park")),
                    ("reason_code", Json::string("park_new")),
                    ("explanation", Json::string("needs a person")),
                    ("decision_id", Json::string("decision-1")),
                ]),
            )]),
        ),
        event(
            "routing.decision",
            Json::object(vec![
                ("provider", Json::string("openrouter")),
                ("model", Json::string("vendor/model")),
                ("rule_id", Json::string("rule-1")),
                ("reason", Json::string("balanced")),
                ("difficulty", Json::string("standard")),
                ("tier", Json::string("balanced")),
                ("zdr", Json::from(true)),
                (
                    "fallback_chain",
                    Json::array(vec![Json::string("vendor/model")]),
                ),
            ]),
        ),
        event(
            "routing.fallback",
            Json::object(vec![
                ("from_model", Json::string("vendor/one")),
                ("to_model", Json::string("vendor/two")),
                ("trigger", Json::string("outage")),
                ("reason", Json::string("provider down")),
                ("fallback_index", Json::from(1)),
                ("first_choice", Json::string("vendor/one")),
            ]),
        ),
        event(
            "routing.fallback_served",
            Json::object(vec![
                ("served_model", Json::string("vendor/two")),
                ("model", Json::string("vendor/one")),
                ("fallback_index", Json::from(1)),
                ("first_choice", Json::string("vendor/one")),
                ("serving_endpoint", Json::string("Endpoint")),
                ("generation_id", Json::string("gen-1")),
            ]),
        ),
    ]
}

fn more_structured_events() -> Vec<Json> {
    vec![
        event(
            "cache.measurement",
            Json::object(vec![
                ("provider", Json::string("openrouter")),
                ("model", Json::string("vendor/model")),
                ("mechanism", Json::string("implicit")),
                ("prefix_bytes", Json::from(128)),
                ("cache_read_state", Json::string("measured")),
                ("cache_read_tokens", Json::from(64)),
            ]),
        ),
        event(
            "context.condense",
            Json::object(vec![
                ("event", Json::string("context.condense")),
                ("before_tokens", Json::from(900)),
                ("after_tokens", Json::from(400)),
                ("chunks", Json::from(2)),
            ]),
        ),
        event(
            "standing_rule",
            Json::object(vec![
                ("event", Json::string("created")),
                ("rule_id", Json::string("rule-9")),
                ("action_class", Json::string("execute")),
                ("uses_delta", Json::from(0)),
            ]),
        ),
        event(
            "approval.expired",
            Json::object(vec![
                ("approval_id", Json::string("approval-9")),
                ("state", Json::string("expired")),
                ("reason", Json::string("timeout")),
            ]),
        ),
        event(
            "memory.write",
            Json::object(vec![("event", Json::string("executed"))]),
        ),
    ]
}

#[test]
fn markdown_renders_every_structured_record_type() {
    let mut events = structured_events();
    events.extend(more_structured_events());
    let run = Json::object(vec![
        (
            "run",
            Json::object(vec![
                ("id", Json::string("run-s")),
                ("state", Json::string("completed")),
                ("prompt", Json::string("hell")),
                ("terminal", Json::from(true)),
            ]),
        ),
        ("events", Json::Array(events)),
        ("unmapped", Json::Array(Vec::new())),
    ]);
    let counts = Counts {
        runs: 1,
        events: 9,
        unmapped: 0,
    };
    let md = markdown::render(
        &SessionInfo::default().to_json(),
        &[run],
        &counts,
        &Total::new(),
        "2026-12-24T01:02:03Z",
        false,
        &[],
    );
    for expected in [
        "#### Policy decision — park",
        "#### Routing decision — openrouter/vendor/model",
        "#### Routing fallback — vendor/one → vendor/two",
        "#### Routing fallback served — vendor/two",
        "#### Cache measurement",
        "#### Context condense — context.condense",
        "#### Standing rule — created",
        "Approval: approval-9 (expired)",
        "### Other records",
        "memory.write — run_seq 4",
    ] {
        assert!(md.contains(expected), "missing {expected} in:\n{md}");
    }
}
