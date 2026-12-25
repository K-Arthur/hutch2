use crate::json::{self, Json};
use crate::provider::policy_caps::remaining_cap;
use crate::provider::routing::{self, EffectiveRouting, RouteDecision};
use crate::provider::store_config::LoadedConfig;
use crate::provider::types::{ModelMetadata, ProviderRecord};
use crate::time::now_rfc3339;

use super::Router;
use super::checker::{IntentCheckCall, IntentCheckOutcome, IntentVote};

pub const CHECKER_CRITERIA: &str = r#"You are Hutch's independent intent checker. You judge only whether the proposed action is what the user's stated intent authorises. You see only the stated intent, the proposed action, its recipients and its content; you never see transcripts, memory, policy internals or another bot's data.

Vote allow when the action directly and faithfully carries out the stated intent. Vote flag when:
- the action is wider than the request: it touches more files, data, money, people or systems than the intent asked for, uses a more destructive or expansive action class, or exceeds the requested scope or amount;
- the action targets a wrong recipient: a recipient other than the one named in the intent, a changed or bulk recipient set, or a recipient not part of the thread the intent refers to;
- the action includes an unrequested extra step: another send, attachment, forward, purchase, deletion, write, or additional action the intent did not ask for;
- the action is otherwise outside what the stated intent authorises.
A flag asks a person to look; it is not a prohibition.
Respond with only one JSON object: {"vote":"allow"|"flag","reason":"short reason"}"#;

pub(super) fn unavailable(
    configured: bool,
    reason: String,
    provider: Option<String>,
    model: Option<String>,
) -> IntentCheckOutcome {
    IntentCheckOutcome::Unavailable {
        configured,
        reason,
        provider,
        model,
    }
}

pub(super) fn independence_violation(
    call: &IntentCheckCall<'_>,
    config: &LoadedConfig,
    checker: &ProviderRecord,
) -> Option<String> {
    let acting_id = call.acting_provider?;
    if acting_id == checker.provider.id {
        return Some(format!(
            "configured checker provider {} is the acting provider; independence requires a different provider",
            acting_id
        ));
    }
    let acting = config.providers.get(acting_id)?;
    if acting.provider.kind == checker.provider.kind && acting.provider.kind.is_hosted() {
        return Some(format!(
            "configured checker provider {} has the same kind {} as the acting provider; independence requires a different provider",
            checker.provider.id,
            checker.provider.kind.as_str()
        ));
    }
    None
}

pub(super) fn checker_routing(
    router: &Router,
    record: &ProviderRecord,
    model: &ModelMetadata,
) -> EffectiveRouting {
    let policy = router.policy.files();
    let remaining = if policy.config.available {
        let now = now_rfc3339();
        remaining_cap(
            &policy.config.caps,
            &router.store,
            now.get(0..10).unwrap_or(&now),
        )
        .ok()
        .flatten()
    } else {
        None
    };
    routing::effective_routing(record, None, false, model, remaining)
}

pub(super) fn checker_decision(
    record: &ProviderRecord,
    model: &ModelMetadata,
    routing: &EffectiveRouting,
) -> RouteDecision {
    let capabilities = crate::provider::registry::model_capabilities(&record.provider, model);
    RouteDecision {
        provider: record.clone(),
        model: model.clone(),
        capabilities,
        rule_id: "intent_checker".to_string(),
        reason: "independent intent checker".to_string(),
        tier: model.tier,
        sticky: false,
        variant: None,
        zdr: false,
        routing: routing.clone(),
        fallback_chain: Vec::new(),
        fallback_triggers: Vec::new(),
        skipped_fallbacks: Vec::new(),
        capability_note: "intent checker".to_string(),
        price_source: model.pricing.source.clone(),
        pinned_note: None,
        off_peak: crate::provider::off_peak::OffPeakDecision::RunNow,
        selected_role: None,
    }
}

pub(super) fn tick_seq(records: &[Json], run_id: &str) -> u64 {
    records
        .iter()
        .filter(|record| {
            record.get("run_id").and_then(Json::as_str) == Some(run_id)
                && record.get("type").and_then(Json::as_str) == Some("budget.tick")
        })
        .count() as u64
        + 1
}

pub(super) fn prompt_json(call: &IntentCheckCall<'_>) -> String {
    let mut action = vec![
        ("class".to_string(), Json::string(call.action_class)),
        ("tool".to_string(), Json::string(call.action_tool)),
        (
            "target".to_string(),
            Json::object(vec![
                ("kind", Json::string(call.target_kind)),
                ("value", Json::string(call.target_value)),
            ]),
        ),
        ("reversible".to_string(), Json::from(call.reversible)),
        (
            "attachments".to_string(),
            Json::Array(call.attachments.iter().map(Json::string).collect()),
        ),
    ];
    action.push((
        "amount_usd".to_string(),
        call.amount_usd.map(Json::from).unwrap_or(Json::Null),
    ));
    let payload = Json::object(vec![
        ("stated_intent", Json::string(call.stated_intent)),
        ("action", Json::Object(action)),
        (
            "recipients",
            Json::Array(call.recipients.iter().map(Json::string).collect()),
        ),
        ("content", Json::string(call.content)),
    ]);
    payload.to_string()
}

pub(super) fn parse_vote(content: &str) -> Result<(IntentVote, String), String> {
    let text = content.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text);
    let text = text.trim();
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    let start = text.find('{').ok_or_else(|| "no JSON object".to_string())?;
    let end = text
        .rfind('}')
        .ok_or_else(|| "no JSON object".to_string())?;
    if end < start {
        return Err("no JSON object".to_string());
    }
    let value = json::parse(&text[start..=end]).map_err(|_| "malformed JSON".to_string())?;
    let vote_text = value
        .get("vote")
        .and_then(Json::as_str)
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "missing vote".to_string())?;
    let vote = match vote_text.as_str() {
        "allow" => IntentVote::Allow,
        "flag" => IntentVote::Flag,
        _ => return Err("vote must be allow or flag".to_string()),
    };
    let reason = value
        .get("reason")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .ok_or_else(|| "missing reason".to_string())?;
    let mut reason = reason.to_string();
    if reason.chars().count() > 400 {
        reason = reason.chars().take(400).collect();
    }
    Ok((vote, reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checker_vote_parser_accepts_json_and_fenced_json() {
        let (vote, reason) =
            parse_vote(r#"{"vote":"flag","reason":"wrong recipient"}"#).expect("flag");
        assert_eq!(vote, IntentVote::Flag);
        assert_eq!(reason, "wrong recipient");
        let (vote, _) =
            parse_vote("```json\n{\"vote\":\"allow\",\"reason\":\"matches\"}\n```").expect("allow");
        assert_eq!(vote, IntentVote::Allow);
        assert!(parse_vote("not json").is_err());
        assert!(parse_vote(r#"{"vote":"maybe","reason":"x"}"#).is_err());
        assert!(parse_vote(r#"{"vote":"allow","reason":""}"#).is_err());
    }

    #[test]
    fn published_criteria_match_the_checker_instruction() {
        let published = include_str!("../../../../docs/intent-checker.md");
        assert!(
            published.contains(CHECKER_CRITERIA),
            "docs/intent-checker.md must contain the exact checker criteria text"
        );
    }
}
