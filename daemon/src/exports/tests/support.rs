use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::json::Json;
use crate::provider::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::scrub::SecretScrubber;
use crate::store::payload::{
    self, ApprovalDecided, ApprovalRequested, CostSummary, Money, PersistentStep, Receipt,
    ToolExecuted, ToolProposed, VerificationCheck,
};
use crate::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunStart, Source, Store, UnitPrices,
};

use super::super::{ExportFormat, ExportRequest, SessionInfo};

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-export-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct FakeCredentials {
    values: HashMap<String, String>,
    fail: bool,
}

impl FakeCredentials {
    pub fn new() -> Self {
        Self {
            values: HashMap::new(),
            fail: false,
        }
    }

    pub fn with(mut self, reference: &str, secret: &str) -> Self {
        self.values
            .insert(reference.to_string(), secret.to_string());
        self
    }

    pub fn failing() -> Self {
        Self {
            values: HashMap::new(),
            fail: true,
        }
    }
}

impl CredentialStore for FakeCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        if self.fail {
            return Err("credential store unavailable".to_string());
        }
        match request.action() {
            SecretAction::Resolve => self
                .values
                .get(request.reference())
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| "missing credential".to_string()),
            SecretAction::Present => Ok(SecretReply::Present(
                self.values.contains_key(request.reference()),
            )),
            _ => Err("operation not supported by test store".to_string()),
        }
    }
}

pub fn open(dir: &TempDir) -> Store {
    Store::open(dir.path().join("transcript").join("events.jsonl")).expect("store")
}

pub fn append(store: &Store, kind: EventType, run_id: &str, payload: Json) -> Json {
    let draft = RecordDraft::new(
        kind,
        run_id,
        "2026-12-24T00:00:01Z",
        Source::hutch("export-test"),
        payload,
    );
    store.append(draft).expect("append")
}

pub fn start(store: &Store, run_id: &str, session: &str, prompt: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some(session.to_string()),
            prompt: prompt.to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "openrouter".to_string(),
            model: "vendor/model".to_string(),
            routing_chain: vec!["vendor/model".to_string()],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-24T00:00:00Z".to_string(),
        })
        .expect("start run");
}

pub fn end_run(store: &Store, run_id: &str, content: &str) {
    append(
        store,
        EventType::RunEnded,
        run_id,
        payload::run_ended(
            "end_turn",
            content,
            1,
            true,
            "2026-12-24T00:00:09Z",
            CostSummary::unknown(),
        ),
    );
}

pub fn scrubber(dir: &TempDir, credentials: FakeCredentials) -> SecretScrubber {
    SecretScrubber::new(dir.path(), Arc::new(credentials))
}

pub fn request(format: ExportFormat, run_ids: &[&str], title: &str) -> ExportRequest {
    ExportRequest {
        format,
        run_ids: run_ids.iter().map(|id| (*id).to_string()).collect(),
        session: SessionInfo {
            id: "local-1".to_string(),
            title: title.to_string(),
            kind: "chat".to_string(),
            assistant_id: "default".to_string(),
            assistant_name: "Hutch".to_string(),
        },
        allow_live_private: false,
    }
}

pub fn seeded_session(store: &Store) {
    seed_first_run(store);
    seed_second_run(store);
}

fn seed_first_run(store: &Store) {
    start(store, "run-1", "session-a", "First question with ``` fence");
    seed_approval_flow(store);
    seed_tool_flow(store);
    append(
        store,
        EventType::RunInterrupted,
        "run-1",
        Json::object(vec![
            ("detail", Json::string("engine stopped")),
            ("ended_at", Json::string("2026-12-24T00:00:08Z")),
        ]),
    );
    seed_priced_tick(store);
    end_run(
        store,
        "run-1",
        "First answer with code:\n\n```rust\nfn main() {}\n```",
    );
    store
        .append_unmapped(
            "run-1",
            "hutch:legacy",
            "legacy record",
            Json::object(vec![("raw_field", Json::string("kept verbatim"))]),
        )
        .expect("unmapped");
}

fn seed_approval_flow(store: &Store) {
    append(
        store,
        EventType::ToolProposed,
        "run-1",
        payload::tool_proposed(&ToolProposed {
            tool_call_id: "call-1",
            tool_name: "shell",
            raw_input: Json::object(vec![("command", Json::string("echo \"hi\""))]),
            status: "pending",
            approval_id: Some("approval-1"),
            proposed_at: "2026-12-24T00:00:01Z",
        }),
    );
    append(
        store,
        EventType::ApprovalRequested,
        "run-1",
        payload::approval_requested(&ApprovalRequested {
            approval_id: "approval-1",
            source_approval_id: "approval-source-1",
            correlated_tool_call_id: Some("call-1"),
            action_class: "execute",
            action_tool: "shell",
            target_kind: "command",
            target_value: "echo \"hi\"",
            kind: None,
            computer: None,
            command: Some("echo \"hi\""),
            summary: "run echo",
            summary_truncated: true,
            cost_so_far: Money::unknown(),
            options: vec!["approve_once", "deny"],
            expires_at: "2026-12-24T01:00:00Z",
            policy_reason: Some("park_new_consequential_action"),
            decision_id: Some("decision-1"),
            requested_at: Some("2026-12-24T00:00:01Z"),
        }),
    );
    append(
        store,
        EventType::ApprovalDecided,
        "run-1",
        payload::approval_decided(&ApprovalDecided {
            approval_id: "approval-1",
            decision: "approve_once",
            option_id: "allow-once",
            decided_by: "user",
            decided_at: "2026-12-24T00:00:02Z",
            standing_rule_id: None,
        }),
    );
}

fn seed_tool_flow(store: &Store) {
    let receipt = Receipt {
        receipt_id: "receipt-1".to_string(),
        kind: "execution".to_string(),
        tool_call_id: "call-1".to_string(),
        approval_id: Some("approval-1".to_string()),
        outcome: "executed".to_string(),
        command: Some("echo \"hi\"".to_string()),
        target: Some("echo \"hi\"".to_string()),
        output: Some("```nested``` output".to_string()),
        output_truncated: true,
        recorded_at: "2026-12-24T00:00:03Z".to_string(),
        source_form: "embedded".to_string(),
    };
    append(
        store,
        EventType::ToolExecuted,
        "run-1",
        payload::tool_executed(&ToolExecuted {
            tool_call_id: "call-1".to_string(),
            tool_name: "shell".to_string(),
            status: "completed".to_string(),
            started_at: "2026-12-24T00:00:02Z".to_string(),
            ended_at: "2026-12-24T00:00:03Z".to_string(),
            output: Some("```nested``` output".to_string()),
            output_truncated: true,
            receipt,
        }),
    );
}

fn seed_priced_tick(store: &Store) {
    let (tick, _) = payload::budget_tick(
        &CostInput {
            cost_id: "cost-1".to_string(),
            generation_id: None,
            serving_endpoint: Some("endpoint".to_string()),
            model: "vendor/model".to_string(),
            provider: "openrouter".to_string(),
            input_tokens: 10,
            output_tokens: 5,
            cached_input_tokens: 0,
            cache_write_input_tokens: 0,
            cache_write_rate_per_token: None,
            total_tokens: 15,
            unit_prices: Some(UnitPrices {
                prompt: 0.000001,
                completion: 0.000002,
                cache_read: 0.0,
            }),
            provider_cost_usd: None,
            reconciliation: Reconciliation::Unavailable,
        },
        Some(0.00002),
        Some(0.00002),
    );
    append(store, EventType::BudgetTick, "run-1", tick);
}

fn seed_second_run(store: &Store) {
    start(store, "run-2", "session-b", "Second question");
    append(
        store,
        EventType::PersistentStep,
        "run-2",
        payload::persistent_step(&PersistentStep {
            turn: 1,
            state_chaining: "previous_response_id",
            response_id: Some("resp-1"),
            store: true,
            completed: true,
            content: "Draft pass",
            usage: CostSummary::unknown().to_json(),
            steps_used: 1,
            verified: Some(false),
            recorded_at: "2026-12-24T00:00:05Z",
        }),
    );
    append(
        store,
        EventType::VerificationCheck,
        "run-2",
        payload::verification_check(&VerificationCheck {
            attempt: 1,
            step: 1,
            passed: false,
            basis: "deterministic",
            checks: vec![Json::object(vec![
                ("kind", Json::string("file_exists")),
                ("path", Json::string("report.md")),
                ("passed", Json::from(false)),
                ("output_tail", Json::string("missing")),
            ])],
            summary: "1 of 1 checks failed",
            recorded_at: "2026-12-24T00:00:06Z",
        }),
    );
    end_run(store, "run-2", "Second answer");
}

pub fn unknown_cost_tick(store: &Store, run_id: &str) {
    let cost = CostInput {
        cost_id: "cost-unknown".to_string(),
        generation_id: None,
        serving_endpoint: None,
        model: "vendor/model".to_string(),
        provider: "openrouter".to_string(),
        input_tokens: 3,
        output_tokens: 2,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 5,
        unit_prices: None,
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (tick, _) = payload::budget_tick(&cost, None, None);
    append(store, EventType::BudgetTick, run_id, tick);
}
