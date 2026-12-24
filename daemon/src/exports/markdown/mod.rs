mod records;
mod render;
mod structured;

use crate::json::Json;
use crate::store::Total;
use crate::versions::EXPORT_SCHEMA_VERSION;

use super::document::Counts;
use render::{
    escape_inline, escape_summary, fence, format_usd, money_text, sanitize_markdown,
    total_cost_text, yaml_string,
};

pub fn render(
    session: &Json,
    runs: &[Json],
    counts: &Counts,
    cost: &Total,
    exported_at: &str,
    private_live: bool,
    warnings: &[String],
) -> String {
    let mut out = String::new();
    write_frontmatter(&mut out, session, counts, cost, exported_at, private_live);
    write_header(&mut out, session, runs, counts, cost, warnings);
    for (index, run) in runs.iter().enumerate() {
        write_run(&mut out, index + 1, run, session);
    }
    out
}

fn write_frontmatter(
    out: &mut String,
    session: &Json,
    counts: &Counts,
    cost: &Total,
    exported_at: &str,
    private_live: bool,
) {
    let total_state = if cost.pricing_available() {
        "known"
    } else {
        "unknown"
    };
    out.push_str("---\n");
    out.push_str(&format!(
        "hutch_export_version: {}\n",
        yaml_string(EXPORT_SCHEMA_VERSION)
    ));
    out.push_str(&format!(
        "session_title: {}\n",
        yaml_string(render::text(session, "title"))
    ));
    out.push_str(&format!(
        "session_kind: {}\n",
        yaml_string(render::text(session, "kind"))
    ));
    out.push_str(&format!(
        "assistant: {}\n",
        yaml_string(render::text(session, "assistant_name"))
    ));
    out.push_str(&format!("exported_at: {}\n", yaml_string(exported_at)));
    out.push_str(&format!("run_count: {}\n", counts.runs));
    out.push_str(&format!("record_count: {}\n", counts.records()));
    out.push_str(&format!("total_cost: {}\n", yaml_string(total_state)));
    out.push_str(&format!("private: {private_live}\n"));
    out.push_str("secrets_scrubbed: true\n");
    out.push_str("---\n\n");
}

fn write_header(
    out: &mut String,
    session: &Json,
    runs: &[Json],
    counts: &Counts,
    cost: &Total,
    warnings: &[String],
) {
    let title = escape_inline(render::text(session, "title"));
    out.push_str(&format!("# {title}\n\n"));
    out.push_str("| | |\n|---|---|\n");
    out.push_str(&format!(
        "| Assistant | {} |\n",
        escape_inline(render::text(session, "assistant_name"))
    ));
    out.push_str(&format!(
        "| Kind | {} |\n",
        escape_inline(render::text(session, "kind"))
    ));
    out.push_str(&format!("| Runs | {} |\n", counts.runs));
    out.push_str(&format!("| Records | {} |\n", counts.records()));
    out.push_str(&format!(
        "| Date span | {} |\n",
        escape_inline(&date_span(runs))
    ));
    out.push_str(&format!(
        "| Models / providers | {} |\n",
        escape_inline(&models_list(runs))
    ));
    out.push_str(&format!(
        "| Total cost | {} |\n\n",
        escape_inline(&total_cost_text(cost))
    ));
    for warning in warnings {
        out.push_str(&format!("> **Note:** {}\n\n", escape_inline(warning)));
    }
}

fn date_span(runs: &[Json]) -> String {
    let mut stamps = Vec::new();
    for run in runs {
        let info = run.get("run").unwrap_or(&Json::Null);
        for key in ["created_at", "started_at", "ended_at"] {
            let value = render::text(info, key);
            if !value.is_empty() {
                stamps.push(value.to_string());
            }
        }
    }
    stamps.sort();
    match (stamps.first(), stamps.last()) {
        (Some(first), Some(last)) if first == last => first.clone(),
        (Some(first), Some(last)) => format!("{first} – {last}"),
        _ => "unknown".to_string(),
    }
}

fn models_list(runs: &[Json]) -> String {
    let mut seen: Vec<String> = Vec::new();
    for run in runs {
        let info = run.get("run").unwrap_or(&Json::Null);
        let provider = render::text(info, "provider");
        let model = render::text(info, "model");
        let label = match (provider.is_empty(), model.is_empty()) {
            (true, true) => continue,
            (true, false) => model.to_string(),
            (false, true) => provider.to_string(),
            (false, false) => format!("{provider}/{model}"),
        };
        if !seen.contains(&label) {
            seen.push(label);
        }
    }
    if seen.is_empty() {
        "unknown".to_string()
    } else {
        seen.join(", ")
    }
}

fn write_run(out: &mut String, number: usize, run: &Json, session: &Json) {
    let info = run.get("run").unwrap_or(&Json::Null);
    let run_id = render::text(info, "id");
    out.push_str(&format!(
        "\n## Run {number} — {}\n\n",
        escape_inline(run_id)
    ));
    write_run_bullets(out, info, run);
    let prompt = render::text(info, "prompt");
    out.push_str("### You\n\n");
    if prompt.trim().is_empty() {
        out.push_str("_(no prompt recorded)_\n\n");
    } else {
        out.push_str(&fence(prompt, "text"));
        out.push('\n');
    }
    write_working_turns(out, run);
    let assistant = escape_inline(render::text(session, "assistant_name"));
    let heading = if assistant.is_empty() {
        "Assistant".to_string()
    } else {
        assistant
    };
    out.push_str(&format!("### {heading}\n\n"));
    match final_content(run) {
        Some(content) if !content.trim().is_empty() => {
            out.push_str(&sanitize_markdown(content));
            if !content.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        _ => out.push_str("_(no reply recorded)_\n\n"),
    }
    records::render(out, run);
}

fn write_run_bullets(out: &mut String, info: &Json, run: &Json) {
    let state = render::text(info, "state");
    let stop = render::text(info, "stop_reason");
    let state_line = if stop.is_empty() {
        state.to_string()
    } else {
        format!("{state} (stop_reason: {stop})")
    };
    bullet(out, "State", &state_line);
    bullet(
        out,
        "Started",
        &unknown_if_empty(render::text(info, "started_at")),
    );
    bullet(
        out,
        "Ended",
        &unknown_if_empty(render::text(info, "ended_at")),
    );
    bullet(out, "Model", &model_line(info));
    let mode = render::text(info, "execution_mode");
    if !mode.is_empty() && mode != "standard" {
        bullet(out, "Execution mode", mode);
    }
    if let Some(variant) = routing_variant(run) {
        bullet(out, "Routing variant", &variant);
    }
    match run.get("run_cap_usd").and_then(Json::as_f64) {
        Some(cap) => bullet(out, "Cap", &format_usd(cap)),
        None => bullet(out, "Cap", "none"),
    }
    bullet(out, "Cost", &money_text(info.get("cost")));
    if let Some(verification) = info
        .get("verification")
        .filter(|value| !matches!(value, Json::Null))
    {
        bullet(out, "Verification", &verification_line(verification));
    }
    out.push('\n');
}

fn bullet(out: &mut String, label: &str, value: &str) {
    out.push_str(&format!("- **{label}:** {}\n", escape_inline(value)));
}

fn unknown_if_empty(value: &str) -> String {
    if value.is_empty() {
        "unknown".to_string()
    } else {
        value.to_string()
    }
}

fn model_line(info: &Json) -> String {
    let model = render::text(info, "model");
    let provider = render::text(info, "provider");
    let backend = render::text(info, "backend");
    let mut parts = Vec::new();
    if !provider.is_empty() {
        parts.push(provider.to_string());
    }
    if !model.is_empty() {
        parts.push(model.to_string());
    }
    if parts.is_empty() {
        parts.push("unknown".to_string());
    }
    let mut line = parts.join(" / ");
    if !backend.is_empty() {
        line.push_str(&format!(" ({backend})"));
    }
    line
}

fn routing_variant(run: &Json) -> Option<String> {
    let events = run.get("events").and_then(Json::as_array)?;
    for event in events {
        if event.get("type").and_then(Json::as_str) != Some("run.started") {
            continue;
        }
        let variant = event
            .get("payload")
            .and_then(|payload| payload.get("routing"))
            .and_then(|routing| routing.get("variant"))
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty());
        if let Some(variant) = variant {
            return Some(variant.to_string());
        }
    }
    None
}

fn verification_line(verification: &Json) -> String {
    let verified = verification
        .get("verified")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let basis = render::text(verification, "basis");
    let attempts = verification
        .get("attempts")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let passed = verification
        .get("checks_passed")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let failed = verification
        .get("checks_failed")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let label = if verified { "verified" } else { "not verified" };
    format!("{label} ({basis}, attempts {attempts}, checks {passed} passed / {failed} failed)")
}

fn write_working_turns(out: &mut String, run: &Json) {
    let Some(events) = run.get("events").and_then(Json::as_array) else {
        return;
    };
    let steps: Vec<&Json> = events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("persistent.step"))
        .collect();
    if steps.is_empty() {
        return;
    }
    out.push_str("### Working turns\n\n");
    for event in steps {
        let payload = event.get("payload").unwrap_or(&Json::Null);
        let turn = payload
            .get("turn")
            .and_then(Json::as_u64)
            .unwrap_or_default();
        let completed = payload
            .get("completed")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let verified = payload.get("verified").and_then(Json::as_bool);
        let state = match (completed, verified) {
            (false, _) => "incomplete",
            (true, Some(true)) => "completed, verified",
            (true, Some(false)) => "completed, not verified",
            (true, None) => "completed",
        };
        let summary = escape_summary(&format!("Turn {turn} — {state}"));
        out.push_str(&format!("<details>\n<summary>{summary}</summary>\n\n"));
        let content = render::text(payload, "content");
        if content.trim().is_empty() {
            out.push_str("_(no content)_\n\n");
        } else {
            out.push_str(&sanitize_markdown(content));
            if !content.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        out.push_str("</details>\n\n");
    }
}

fn final_content(run: &Json) -> Option<&str> {
    let events = run.get("events").and_then(Json::as_array)?;
    events
        .iter()
        .rev()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("run.ended"))
        .find_map(|event| {
            event
                .get("payload")
                .and_then(|payload| payload.get("content"))
                .and_then(Json::as_str)
        })
}
