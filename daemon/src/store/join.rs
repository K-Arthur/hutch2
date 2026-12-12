use crate::json::Json;

#[derive(Clone, Debug)]
pub struct ApprovalJoin {
    pub approval_id: String,
    pub source_approval_id: String,
    pub requested_run_seq: u32,
    pub decision: Option<String>,
    pub option_id: Option<String>,
    pub decided_by: Option<String>,
    pub decided_run_seq: Option<u32>,
}

impl ApprovalJoin {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("approval_id", Json::string(&self.approval_id)),
            ("source_approval_id", Json::string(&self.source_approval_id)),
            ("requested_run_seq", Json::from(self.requested_run_seq)),
            ("decision", Json::from(self.decision.clone())),
            ("option_id", Json::from(self.option_id.clone())),
            ("decided_by", Json::from(self.decided_by.clone())),
            ("decided_run_seq", Json::from(self.decided_run_seq)),
            ("correlation", Json::string("sequence")),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ReceiptJoin {
    pub receipt_id: String,
    pub kind: String,
    pub source_form: String,
    pub outcome: String,
    pub approval_id: Option<String>,
    pub run_seq: u32,
}

impl ReceiptJoin {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("receipt_id", Json::string(&self.receipt_id)),
            ("kind", Json::string(&self.kind)),
            ("source_form", Json::string(&self.source_form)),
            ("outcome", Json::string(&self.outcome)),
            ("approval_id", Json::from(self.approval_id.clone())),
            ("run_seq", Json::from(self.run_seq)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ToolCallJoin {
    pub tool_call_id: String,
    pub tool_name: String,
    pub proposed_run_seq: u32,
    pub approval: Option<ApprovalJoin>,
    pub receipt: Option<ReceiptJoin>,
}

impl ToolCallJoin {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("tool_call_id", Json::string(&self.tool_call_id)),
            ("tool_name", Json::string(&self.tool_name)),
            ("proposed_run_seq", Json::from(self.proposed_run_seq)),
            (
                "approval",
                match &self.approval {
                    Some(approval) => approval.to_json(),
                    None => Json::Null,
                },
            ),
            (
                "receipt",
                match &self.receipt {
                    Some(receipt) => receipt.to_json(),
                    None => Json::Null,
                },
            ),
        ])
    }
}

struct Request {
    approval_id: String,
    source_approval_id: String,
    tool_name: String,
    run_seq: u32,
    consumed: bool,
}

struct Decision {
    decision: String,
    option_id: String,
    decided_by: String,
    run_seq: u32,
}

pub fn join_tool_calls(events: &[Json]) -> Vec<ToolCallJoin> {
    let mut requests = Vec::new();
    let mut decisions: std::collections::HashMap<String, Decision> =
        std::collections::HashMap::new();
    for event in events {
        let run_seq = event.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
        let Some(payload) = event.get("payload") else {
            continue;
        };
        match event.get("type").and_then(Json::as_str) {
            Some("approval.requested") => requests.push(Request {
                approval_id: text(payload, "approval_id"),
                source_approval_id: text(payload, "source_approval_id"),
                tool_name: payload
                    .get("action")
                    .map(|action| text(action, "tool"))
                    .unwrap_or_default(),
                run_seq,
                consumed: false,
            }),
            Some("approval.decided") => {
                decisions.insert(
                    text(payload, "approval_id"),
                    Decision {
                        decision: text(payload, "decision"),
                        option_id: text(payload, "option_id"),
                        decided_by: text(payload, "decided_by"),
                        run_seq,
                    },
                );
            }
            _ => {}
        }
    }
    let mut joins = Vec::new();
    for event in events {
        if event.get("type").and_then(Json::as_str) != Some("tool.proposed") {
            continue;
        }
        let Some(payload) = event.get("payload") else {
            continue;
        };
        let tool_call_id = text(payload, "tool_call_id");
        let tool_name = text(payload, "tool_name");
        let proposed_run_seq = event.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
        let approval = match_request(&mut requests, &decisions, &tool_name, proposed_run_seq);
        let receipt = find_receipt(events, &tool_call_id, proposed_run_seq);
        joins.push(ToolCallJoin {
            tool_call_id,
            tool_name,
            proposed_run_seq,
            approval,
            receipt,
        });
    }
    joins
}

fn match_request(
    requests: &mut [Request],
    decisions: &std::collections::HashMap<String, Decision>,
    tool_name: &str,
    proposed_run_seq: u32,
) -> Option<ApprovalJoin> {
    let request = requests
        .iter_mut()
        .filter(|request| {
            !request.consumed
                && request.run_seq < proposed_run_seq
                && request.tool_name == tool_name
        })
        .max_by_key(|request| request.run_seq)?;
    request.consumed = true;
    let decision = decisions.get(&request.approval_id);
    Some(ApprovalJoin {
        approval_id: request.approval_id.clone(),
        source_approval_id: request.source_approval_id.clone(),
        requested_run_seq: request.run_seq,
        decision: decision.map(|decision| decision.decision.clone()),
        option_id: decision.map(|decision| decision.option_id.clone()),
        decided_by: decision.map(|decision| decision.decided_by.clone()),
        decided_run_seq: decision.map(|decision| decision.run_seq),
    })
}

fn find_receipt(events: &[Json], tool_call_id: &str, proposed_run_seq: u32) -> Option<ReceiptJoin> {
    events
        .iter()
        .filter(|event| event.get("run_seq").and_then(Json::as_u32).unwrap_or(0) > proposed_run_seq)
        .find_map(|event| receipt_from(event, tool_call_id))
}

fn receipt_from(event: &Json, tool_call_id: &str) -> Option<ReceiptJoin> {
    let run_seq = event.get("run_seq").and_then(Json::as_u32).unwrap_or(0);
    let event_type = event.get("type").and_then(Json::as_str)?;
    let payload = event.get("payload")?;
    let receipt = match event_type {
        "tool.executed"
            if payload.get("tool_call_id").and_then(Json::as_str) == Some(tool_call_id) =>
        {
            payload.get("receipt")?
        }
        "receipt.stored" => payload.get("receipt")?,
        _ => return None,
    };
    if receipt.get("tool_call_id").and_then(Json::as_str) != Some(tool_call_id) {
        return None;
    }
    Some(ReceiptJoin {
        receipt_id: text(receipt, "receipt_id"),
        kind: text(receipt, "kind"),
        source_form: text(receipt, "source_form"),
        outcome: text(receipt, "outcome"),
        approval_id: receipt
            .get("approval_id")
            .and_then(Json::as_str)
            .map(str::to_string),
        run_seq,
    })
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}
