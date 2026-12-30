//! Proposed-call construction for the `web_search` tool.

use hutch_policy::{Action, ActionClass, Money, Target, TargetKind};

use crate::tools::{ProposedCall, ToolHost};

use super::{SERVER_TOOL, TOOL_NAME, WebSearchInput, providers, wire};

pub(super) fn provider_tool_name(definition: &providers::SearchProviderDef) -> String {
    if definition.id == providers::DEFAULT_PROVIDER {
        SERVER_TOOL.to_string()
    } else {
        format!("{}:web_search", definition.id)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_call(
    host: &ToolHost,
    run_id: &str,
    skill_id: &str,
    prompt: &str,
    input: &WebSearchInput,
    max_results: u32,
    definition: &'static providers::SearchProviderDef,
    notice: &str,
    receipt_target: &str,
) -> ProposedCall {
    let label = provider_tool_name(definition);
    let action = Action {
        class: ActionClass::Network,
        tool: TOOL_NAME.to_string(),
        target: Target {
            kind: TargetKind::Domain,
            value: definition.host.to_string(),
            display: Some(format!("{label} (outside Zero Data Retention routing)")),
        },
        intent: prompt.to_string(),
        content_summary: Some(input.query.chars().take(200).collect()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: Some(Money::unknown()),
        reversible: true,
    };
    ProposedCall {
        run_id: run_id.to_string(),
        tool_call_id: host.mint_call_id("websearch"),
        tool_name: TOOL_NAME.to_string(),
        source_ref: "hutch:web_search".to_string(),
        raw_input: wire::raw_input(skill_id, input, max_results, definition, notice),
        action,
        summary: format!(
            "web search for skill {skill_id}: {} — {notice}",
            input.query.chars().take(120).collect::<String>(),
        ),
        receipt_target: receipt_target.to_string(),
    }
}
