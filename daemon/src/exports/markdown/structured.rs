use crate::json::Json;

use super::render::{
    escape_inline, event_type, fence, format_usd, join_text, opt_line, payload, text,
};

pub fn budget_table(out: &mut String, events: &[Json]) {
    let ticks: Vec<&Json> = events
        .iter()
        .filter(|event| event_type(event) == "budget.tick")
        .collect();
    if ticks.is_empty() {
        return;
    }
    out.push_str("\n### Budget\n\n");
    out.push_str("| # | Model | Provider | Tokens | Priced | Unpriced | Computed | Status |\n");
    out.push_str("|---|---|---|---:|---:|---:|---|---|\n");
    for (index, event) in ticks.iter().enumerate() {
        let cost = payload(event).get("cost").unwrap_or(&Json::Null);
        let priced = cost
            .get("pricing_available")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let computed = if priced {
            cost.get("computed_usd")
                .and_then(Json::as_f64)
                .map(format_usd)
                .unwrap_or_else(|| "unknown".to_string())
        } else {
            "unknown".to_string()
        };
        let status = if priced { "priced" } else { "unpriced" };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            index + 1,
            escape_inline(text(cost, "model")),
            escape_inline(text(cost, "provider")),
            count(cost, "total_tokens"),
            count(cost, "priced_tokens"),
            count(cost, "unpriced_tokens"),
            computed,
            status,
        ));
    }
}

pub fn policy(out: &mut String, event: &Json) {
    let payload = payload(event);
    let decision = payload.get("decision").unwrap_or(payload);
    let verdict = text(decision, "decision");
    let heading = if verdict.is_empty() {
        "unknown"
    } else {
        verdict
    };
    out.push_str(&format!(
        "\n#### Policy decision — {}\n\n",
        escape_inline(heading)
    ));
    opt_line(out, "Reason", text(decision, "reason_code"));
    opt_line(out, "Explanation", text(decision, "explanation"));
    opt_line(out, "Decision id", text(decision, "decision_id"));
    if let Some(rule) = decision
        .get("matched_rule")
        .filter(|value| !matches!(value, Json::Null))
    {
        let kind = text(rule, "kind");
        let id = text(rule, "id");
        let label = if id.is_empty() {
            kind.to_string()
        } else {
            format!("{kind}:{id}")
        };
        opt_line(out, "Matched rule", &label);
    }
    opt_line(out, "Approval", text(payload, "approval_id"));
}

pub fn routing_decision(out: &mut String, event: &Json) {
    let value = payload(event);
    let label = model_label(value);
    out.push_str(&format!(
        "\n#### Routing decision — {}\n\n",
        escape_inline(&label)
    ));
    let rule = format!("{} ({})", text(value, "rule_id"), text(value, "reason"));
    opt_line(out, "Rule", &rule);
    let tier = format!("{}/{}", text(value, "difficulty"), text(value, "tier"));
    opt_line(out, "Tier", &tier);
    opt_line(out, "Variant", text(value, "variant"));
    let zdr = if value.get("zdr").and_then(Json::as_bool).unwrap_or(false) {
        "on"
    } else {
        "off"
    };
    opt_line(out, "ZDR", zdr);
    opt_line(out, "Fallback chain", &join_text(value, "fallback_chain"));
    opt_line(out, "Reasoning effort", text(value, "reasoning_effort"));
}

pub fn routing_fallback(out: &mut String, event: &Json) {
    let value = payload(event);
    let heading = format!(
        "{} → {}",
        text(value, "from_model"),
        text(value, "to_model")
    );
    out.push_str(&format!(
        "\n#### Routing fallback — {}\n\n",
        escape_inline(&heading)
    ));
    opt_line(out, "Trigger", text(value, "trigger"));
    opt_line(out, "Reason", text(value, "reason"));
    opt_line(out, "Fallback index", &count(value, "fallback_index"));
    opt_line(out, "First choice", text(value, "first_choice"));
}

pub fn routing_served(out: &mut String, event: &Json) {
    let value = payload(event);
    out.push_str(&format!(
        "\n#### Routing fallback served — {}\n\n",
        escape_inline(text(value, "served_model"))
    ));
    opt_line(out, "Attempted model", text(value, "model"));
    opt_line(out, "Fallback index", &count(value, "fallback_index"));
    opt_line(out, "First choice", text(value, "first_choice"));
    opt_line(out, "Serving endpoint", text(value, "serving_endpoint"));
    opt_line(out, "Generation", text(value, "generation_id"));
}

pub fn cache(out: &mut String, event: &Json) {
    let value = payload(event);
    let heading = format!(
        "{} · {} · {}",
        text(value, "provider"),
        text(value, "model"),
        text(value, "mechanism")
    );
    out.push_str(&format!(
        "\n#### Cache measurement — {}\n\n",
        escape_inline(&heading)
    ));
    opt_line(out, "Prefix bytes", &count(value, "prefix_bytes"));
    opt_line(out, "Cache read", text(value, "cache_read_state"));
    opt_line(out, "Cache read tokens", &count(value, "cache_read_tokens"));
    opt_line(
        out,
        "Unpriced cache",
        &count(value, "unpriced_cache_tokens"),
    );
    opt_line(out, "Cache write", text(value, "cache_write_state"));
    opt_line(
        out,
        "Cache write tokens",
        &count(value, "cache_write_tokens"),
    );
}

pub fn context(out: &mut String, event: &Json) {
    let value = payload(event);
    let kind = text(value, "event");
    let heading = if kind.is_empty() {
        "context.condense"
    } else {
        kind
    };
    out.push_str(&format!(
        "\n#### Context condense — {}\n\n",
        escape_inline(heading)
    ));
    opt_line(out, "Before tokens", &count(value, "before_tokens"));
    opt_line(out, "After tokens", &count(value, "after_tokens"));
    opt_line(out, "Chunks", &count(value, "chunks"));
    opt_line(out, "Kind", text(value, "kind"));
    opt_line(out, "Why", text(value, "why"));
    opt_line(out, "Plain language", text(value, "plain_language"));
}

pub fn standing_rule(out: &mut String, event: &Json) {
    let value = payload(event);
    let change = text(value, "event");
    let heading = if change.is_empty() {
        "standing rule"
    } else {
        change
    };
    out.push_str(&format!(
        "\n#### Standing rule — {}\n\n",
        escape_inline(heading)
    ));
    opt_line(out, "Rule", text(value, "rule_id"));
    opt_line(out, "Action class", text(value, "action_class"));
    opt_line(out, "Scope", text(value, "scope"));
    opt_line(out, "Expires", text(value, "expires_at"));
    opt_line(out, "Max uses", &count(value, "max_uses"));
    opt_line(out, "Uses delta", &count(value, "uses_delta"));
    opt_line(out, "Reason", text(value, "reason_code"));
    opt_line(out, "Message", text(value, "message"));
}

pub fn verification(out: &mut String, event: &Json) {
    let value = payload(event);
    let passed = value.get("passed").and_then(Json::as_bool).unwrap_or(false);
    let heading = format!(
        "attempt {}, step {}: {}",
        count(value, "attempt"),
        count(value, "step"),
        if passed { "passed" } else { "failed" }
    );
    out.push_str(&format!(
        "\n#### Verification — {}\n\n",
        escape_inline(&heading)
    ));
    opt_line(out, "Basis", text(value, "basis"));
    opt_line(out, "Summary", text(value, "summary"));
    let checks = value.get("checks").and_then(Json::as_array).unwrap_or(&[]);
    for check in checks {
        let kind = text(check, "kind");
        let detail = check_detail(check);
        let outcome = if check.get("passed").and_then(Json::as_bool).unwrap_or(false) {
            "passed"
        } else {
            "failed"
        };
        let line = if detail.is_empty() {
            format!("- {kind}: {outcome}")
        } else {
            format!("- {kind} {detail}: {outcome}")
        };
        out.push_str(&escape_inline(&line));
        out.push('\n');
        let tail = text(check, "output_tail");
        if !tail.is_empty() {
            out.push('\n');
            out.push_str(&fence(tail, "text"));
            out.push('\n');
        }
    }
}

fn check_detail(check: &Json) -> String {
    for key in ["command", "path", "name"] {
        let value = check.get(key);
        if let Some(value) = value {
            if let Some(text_value) = value.as_str() {
                return text_value.to_string();
            }
            if let Some(items) = value.as_array() {
                let parts: Vec<&str> = items.iter().filter_map(Json::as_str).collect();
                return parts.join(" ");
            }
        }
    }
    String::new()
}

fn count(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_u64)
        .map(|number| number.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn model_label(value: &Json) -> String {
    let provider = text(value, "provider");
    let model = text(value, "model");
    match (provider.is_empty(), model.is_empty()) {
        (true, true) => "unknown".to_string(),
        (true, false) => model.to_string(),
        (false, true) => provider.to_string(),
        (false, false) => format!("{provider}/{model}"),
    }
}
