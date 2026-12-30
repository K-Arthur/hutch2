use crate::json::Json;
use crate::provider::context::{
    self, CondenseBlock, CondenseBlockKind, CondenseInput, FiredCondense, HistoryOutcome,
    MAX_CONDENSE_REQUEST_TOKENS,
};
use crate::provider::housekeeping;
use crate::provider::routing::RouteDecision;
use crate::store::{EventType, RecordDraft, Source};
use crate::time::now_rfc3339;

use super::condense::HousekeepingTarget;
use super::{Router, RouterError};

pub(super) struct ContextBody {
    pub body: Json,
    pub condensed: bool,
    pub context_limit_shrink: bool,
}

impl Router {
    pub(super) fn prepare_context(
        &self,
        run_id: &str,
        bot_id: &str,
        body: &Json,
        decision: &RouteDecision,
        secret: Option<&str>,
        private: bool,
    ) -> Result<ContextBody, RouterError> {
        let messages = message_array(body)?;
        let fraction = context::threshold_fraction(&self.app_data).map_err(RouterError::new)?;
        let previous = self.context.blocks(run_id);
        let frozen = self.context.frozen(run_id);
        let allow_condense = self.context.blocked(run_id).is_none();
        let target = self.housekeeping_target(bot_id, decision, secret, private);
        let outcome = {
            let mut summarize = |input: &CondenseInput| {
                self.condense_chunk(run_id, bot_id, &target, private, input)
            };
            let route_key = format!("{}/{}", decision.provider.provider.id, decision.model.id);
            context::process_history_for_model(
                messages,
                &previous,
                &frozen,
                &route_key,
                decision.model.context_length,
                fraction,
                allow_condense,
                &mut summarize,
            )
        }
        .map_err(RouterError::new)?;
        let condensed = outcome.fired.is_some();
        let context_limit_shrink = outcome.context_limit_shrink;
        self.apply_outcome(run_id, &outcome, &target, private)?;
        Ok(ContextBody {
            body: replace_messages(body, outcome.messages),
            condensed,
            context_limit_shrink,
        })
    }

    fn apply_outcome(
        &self,
        run_id: &str,
        outcome: &HistoryOutcome,
        target: &HousekeepingTarget,
        private: bool,
    ) -> Result<(), RouterError> {
        if let Some(block) = &outcome.blocked {
            self.context.mark_blocked(run_id, block.clone());
            if !private {
                self.record_blocked(run_id, block, target)?;
            }
        }
        self.context.replace_blocks(run_id, outcome.blocks.clone());
        self.context.replace_frozen(run_id, outcome.frozen.clone());
        let Some(fired) = &outcome.fired else {
            return Ok(());
        };
        if private {
            return Ok(());
        }
        let route = target
            .route
            .as_ref()
            .map_err(|message| RouterError::new(message.clone()))?;
        let raw = condense_event(outcome, fired, route);
        let draft = RecordDraft::new(
            EventType::ContextCondense,
            run_id,
            now_rfc3339(),
            Source::hutch("hutch:context"),
            raw,
        );
        self.store.append(draft).map(|_| ()).map_err(store_error)
    }

    fn record_blocked(
        &self,
        run_id: &str,
        block: &CondenseBlock,
        target: &HousekeepingTarget,
    ) -> Result<(), RouterError> {
        let route = target.route.as_ref().ok();
        let route_desc =
            housekeeping::route_descriptor(housekeeping::CONDENSER_STEP, route, &target.policy);
        let diagnostic = diagnostic_json(block);
        let first_check = first_check(block.kind);
        let raw = Json::object(vec![
            ("event", Json::string("context.condense.blocked")),
            ("step", Json::string(housekeeping::CONDENSER_STEP)),
            ("blocked", Json::from(true)),
            ("kind", Json::string(block.kind.as_str())),
            ("resumable", Json::from(true)),
            ("why", Json::string(&block.message)),
            ("plain_language", Json::string(blocked_plain(block, route))),
            ("housekeeping_route", route_desc.clone()),
            ("first_check", Json::string(first_check)),
            ("diagnostic", diagnostic),
        ]);
        let draft = RecordDraft::new(
            EventType::ContextCondense,
            run_id,
            now_rfc3339(),
            Source::hutch("hutch:context"),
            raw,
        );
        self.store.append(draft).map(|_| ()).map_err(store_error)
    }
}

fn first_check(kind: CondenseBlockKind) -> &'static str {
    match kind {
        CondenseBlockKind::Budget => "run_budget",
        CondenseBlockKind::Cap => "condense_cap",
        CondenseBlockKind::Billing | CondenseBlockKind::Route | CondenseBlockKind::Provider => {
            "housekeeping_route"
        }
    }
}

fn diagnostic_json(block: &CondenseBlock) -> Json {
    let checks: &[&str] = match block.kind {
        CondenseBlockKind::Billing => &["housekeeping_route", "run_budget", "provider_allowance"],
        CondenseBlockKind::Budget => &["housekeeping_route", "run_budget"],
        CondenseBlockKind::Cap => &["housekeeping_route", "condense_cap"],
        CondenseBlockKind::Route => &["housekeeping_route"],
        CondenseBlockKind::Provider => &["housekeeping_route", "provider_allowance"],
    };
    Json::object(vec![
        ("first_check", Json::string(first_check(block.kind))),
        (
            "checks",
            Json::Array(checks.iter().map(|value| Json::string(*value)).collect()),
        ),
    ])
}

fn blocked_plain(block: &CondenseBlock, route: Option<&RouteDecision>) -> String {
    let route_text = match route {
        Some(route) => format!(
            "provider {} and model {} ({})",
            route.provider.provider.id,
            route.model.id,
            route.tier.as_str()
        ),
        None => "no cheap or local route".to_string(),
    };
    let why = block.message.trim_end_matches('.');
    if block.kind == CondenseBlockKind::Billing {
        format!(
            "Housekeeping route checked first: the condenser route ({route_text}) failed on billing while the run's main agent can continue. What is blocked: context condensing ({why}). The run continues with uncondensed history and stays resumable from the store."
        )
    } else {
        format!(
            "What is blocked: context condensing on the housekeeping condenser route ({route_text}); why: {why}. The run continues with uncondensed history and stays resumable from the store."
        )
    }
}

fn message_array(body: &Json) -> Result<&[Json], RouterError> {
    body.get("messages")
        .and_then(Json::as_array)
        .ok_or_else(|| RouterError::new("proxied request body has no messages array"))
}

fn condense_event(
    outcome: &HistoryOutcome,
    fired: &FiredCondense,
    decision: &RouteDecision,
) -> Json {
    Json::object(vec![
        ("event", Json::string("context.condense")),
        (
            "threshold",
            Json::object(vec![
                ("basis", Json::string("fraction_of_context_length")),
                ("fraction", Json::from(outcome.fraction)),
                ("context_length", Json::from(outcome.context_length)),
                ("threshold_tokens", Json::from(outcome.threshold_tokens)),
            ]),
        ),
        ("before_tokens", Json::from(fired.before_tokens)),
        ("after_tokens", Json::from(fired.after_tokens)),
        ("before_bytes", Json::from(fired.before_bytes)),
        ("after_bytes", Json::from(fired.after_bytes)),
        ("original_tokens", Json::from(outcome.original_tokens)),
        ("layer_one_tokens", Json::from(outcome.layer_one_tokens)),
        ("chunks", Json::from(fired.chunks)),
        (
            "request_cap_tokens",
            Json::from(MAX_CONDENSE_REQUEST_TOKENS),
        ),
        (
            "span",
            Json::object(vec![
                ("index", Json::from(fired.span)),
                ("messages", Json::from(fired.source_count)),
                ("source_sha256", Json::string(&fired.source_hash)),
            ]),
        ),
        (
            "model_used",
            Json::object(vec![
                ("provider", Json::string(&decision.provider.provider.id)),
                ("model", Json::string(&decision.model.id)),
            ]),
        ),
    ])
}

fn replace_messages(body: &Json, messages: Vec<Json>) -> Json {
    let Json::Object(mut entries) = body.clone() else {
        return body.clone();
    };
    if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "messages") {
        entry.1 = Json::Array(messages);
    } else {
        entries.push(("messages".to_string(), Json::Array(messages)));
    }
    Json::Object(entries)
}

pub(super) fn store_error(error: crate::store::StoreError) -> RouterError {
    RouterError::new(format!("transcript store: {error}"))
}

use crate::provider::protocol::ProviderProtocol;

pub(super) fn proxy_chat_compatible(protocol: ProviderProtocol) -> bool {
    use ProviderProtocol as P;
    matches!(
        protocol,
        P::OpenAiChatCompletions
            | P::OpenAiCompatible
            | P::Gateway
            | P::AzureOpenAi
            | P::BedrockMantle
    )
}
