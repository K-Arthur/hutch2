use crate::provider::pricing::ResolvedPricing;
use crate::provider::prompt;
use crate::provider::request::{self, ProviderAnswer};
use crate::provider::routing::{self, RouteDecision};
use crate::provider::store_config;
use crate::provider::types::{
    AuthMethod, Difficulty, IntentCheckerChoice, ModelMetadata, ProviderRecord, Tier,
};
use crate::store::payload;
use crate::store::{Direction, EventType, RecordDraft, Source, SourceKind, run_total};
use crate::time::now_rfc3339;

use super::Router;
use super::checker_support::{
    checker_decision, checker_routing, independence_violation, parse_vote, prompt_json, tick_seq,
    unavailable,
};
use super::record::build_cost_with_id;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentVote {
    Allow,
    Flag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentCheckVote {
    pub vote: IntentVote,
    pub reason: String,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntentCheckOutcome {
    Vote(IntentCheckVote),
    Unavailable {
        configured: bool,
        reason: String,
        provider: Option<String>,
        model: Option<String>,
    },
}

pub struct IntentCheckCall<'a> {
    pub run_id: &'a str,
    pub bot_id: &'a str,
    pub acting_provider: Option<&'a str>,
    pub acting_model: Option<&'a str>,
    pub stated_intent: &'a str,
    pub action_class: &'a str,
    pub action_tool: &'a str,
    pub target_kind: &'a str,
    pub target_value: &'a str,
    pub content: &'a str,
    pub recipients: &'a [String],
    pub attachments: &'a [String],
    pub amount_usd: Option<f64>,
    pub reversible: bool,
}

struct CheckerSetup {
    record: ProviderRecord,
    model: ModelMetadata,
    secret: Option<String>,
}

impl Router {
    pub fn check_intent(&self, call: &IntentCheckCall<'_>) -> IntentCheckOutcome {
        let setup = match self.resolve_checker(call) {
            Ok(setup) => setup,
            Err(outcome) => return outcome,
        };
        self.send_checker(call, &setup)
    }

    fn resolve_checker(
        &self,
        call: &IntentCheckCall<'_>,
    ) -> Result<CheckerSetup, IntentCheckOutcome> {
        let choice = self.checker_choice()?;
        let config = self.checker_config(&choice)?;
        let (record, model) = self.checker_model(&config, &choice)?;
        self.checker_setup(call, &config, record, model)
    }

    fn checker_config(
        &self,
        choice: &IntentCheckerChoice,
    ) -> Result<std::sync::Arc<store_config::LoadedConfig>, IntentCheckOutcome> {
        self.load().map_err(|error| {
            unavailable(
                true,
                format!("intent checker configuration: {}", error.message),
                Some(choice.provider.clone()),
                Some(choice.model.clone()),
            )
        })
    }

    fn checker_model(
        &self,
        config: &store_config::LoadedConfig,
        choice: &IntentCheckerChoice,
    ) -> Result<(ProviderRecord, ModelMetadata), IntentCheckOutcome> {
        let record = config
            .providers
            .get(&choice.provider)
            .cloned()
            .ok_or_else(|| {
                unavailable(
                    true,
                    format!("checker provider {} is not declared", choice.provider),
                    Some(choice.provider.clone()),
                    Some(choice.model.clone()),
                )
            })?;
        let model = record.model(&choice.model).cloned().ok_or_else(|| {
            unavailable(
                true,
                format!(
                    "checker model {} is not declared by provider {}",
                    choice.model, choice.provider
                ),
                Some(choice.provider.clone()),
                Some(choice.model.clone()),
            )
        })?;
        Ok((record, model))
    }

    fn checker_setup(
        &self,
        call: &IntentCheckCall<'_>,
        config: &store_config::LoadedConfig,
        record: ProviderRecord,
        model: ModelMetadata,
    ) -> Result<CheckerSetup, IntentCheckOutcome> {
        let checker = |reason: String| {
            unavailable(
                true,
                reason,
                Some(record.provider.id.clone()),
                Some(model.id.clone()),
            )
        };
        if let Some(reason) = independence_violation(call, config, &record) {
            return Err(checker(reason));
        }
        if !matches!(model.tier, Tier::Cheap | Tier::Local) {
            return Err(checker(
                "the configured checker model is not a cheap model".to_string(),
            ));
        }
        let secret = self.secret_for(&record, call.bot_id).map_err(|error| {
            checker(format!("checker credential unavailable: {}", error.message))
        })?;
        if record.provider.auth.method == AuthMethod::None && record.provider.kind.is_hosted() {
            return Err(checker(
                "the checker provider needs a credential".to_string(),
            ));
        }
        Ok(CheckerSetup {
            record,
            model,
            secret,
        })
    }

    fn checker_choice(&self) -> Result<IntentCheckerChoice, IntentCheckOutcome> {
        let exists = store_config::router_path(&self.app_data).exists();
        let router = match self.config_cache.router(&self.app_data) {
            Ok(Some(router)) => router,
            Ok(None) => {
                return Err(unavailable(
                    exists,
                    format!(
                        "intent checker configuration unavailable: cannot read {}",
                        store_config::router_path(&self.app_data).display()
                    ),
                    None,
                    None,
                ));
            }
            Err(error) => {
                return Err(unavailable(
                    exists,
                    format!("intent checker configuration unavailable: {error}"),
                    None,
                    None,
                ));
            }
        };
        router.intent_checker.clone().ok_or_else(|| {
            unavailable(
                false,
                "intent_checker is not configured in router.json".to_string(),
                None,
                None,
            )
        })
    }

    fn send_checker(&self, call: &IntentCheckCall<'_>, setup: &CheckerSetup) -> IntentCheckOutcome {
        let answer = match self.attempt_checker(call, setup) {
            Ok(answer) => answer,
            Err(outcome) => return outcome,
        };
        let routing = checker_routing(self, &setup.record, &setup.model);
        let decision = checker_decision(&setup.record, &setup.model, &routing);
        let pricing = self.resolve_pricing(&decision, &setup.model, &answer);
        if let Err(error) = self.record_intent_cost(call, &decision, &answer, pricing) {
            return unavailable(
                true,
                format!("checker cost tick failed: {error}"),
                Some(setup.record.provider.id.clone()),
                Some(setup.model.id.clone()),
            );
        }
        match parse_vote(&answer.content) {
            Ok((vote, reason)) => IntentCheckOutcome::Vote(IntentCheckVote {
                vote,
                reason,
                provider: setup.record.provider.id.clone(),
                model: setup.model.id.clone(),
            }),
            Err(error) => unavailable(
                true,
                format!("checker returned an invalid vote: {error}"),
                Some(setup.record.provider.id.clone()),
                Some(setup.model.id.clone()),
            ),
        }
    }

    fn attempt_checker(
        &self,
        call: &IntentCheckCall<'_>,
        setup: &CheckerSetup,
    ) -> Result<ProviderAnswer, IntentCheckOutcome> {
        let mut run_request = routing::RunRequest::new(prompt_json(call));
        run_request.bot_id = "intent-checker".to_string();
        run_request.system = super::checker_support::CHECKER_CRITERIA.to_string();
        run_request.difficulty = Difficulty::Trivial;
        run_request.max_tokens = 180;
        run_request.user_visible = false;
        let routing = checker_routing(self, &setup.record, &setup.model);
        let assembly = prompt::assemble(&run_request);
        let request = request::build_request(
            &setup.record.provider,
            &setup.model,
            &run_request,
            None,
            &routing,
            setup.secret.as_deref(),
            &assembly,
        )
        .map_err(|error| {
            unavailable(
                true,
                format!("checker request: {error}"),
                Some(setup.record.provider.id.clone()),
                Some(setup.model.id.clone()),
            )
        })?;
        request::send_attempt(self.transport.as_ref(), &request, &setup.record.provider).map_err(
            |error| {
                let message = match setup.secret.as_deref() {
                    Some(secret) if !secret.is_empty() => {
                        error.message.replace(secret, "[redacted]")
                    }
                    _ => error.message,
                };
                unavailable(
                    true,
                    format!("checker call failed: {message}"),
                    Some(setup.record.provider.id.clone()),
                    Some(setup.model.id.clone()),
                )
            },
        )
    }

    fn record_intent_cost(
        &self,
        call: &IntentCheckCall<'_>,
        decision: &RouteDecision,
        answer: &ProviderAnswer,
        pricing: ResolvedPricing,
    ) -> Result<(), String> {
        let records = self.store.records().map_err(|error| error.to_string())?;
        let tick_seq = tick_seq(&records, call.run_id);
        let (cost, _, tick_total) = build_cost_with_id(
            format!("cost-{}-intent-{tick_seq}", call.run_id),
            decision,
            &decision.model,
            answer,
            pricing,
        );
        let total = run_total(&records, call.run_id).merged(tick_total);
        let (payload, _) = payload::budget_tick(&cost, total.spent_usd(), total.spent_usd());
        self.store
            .append(RecordDraft::new(
                EventType::BudgetTick,
                call.run_id,
                now_rfc3339(),
                Source {
                    kind: SourceKind::Provider,
                    reference: decision.provider.provider.id.clone(),
                    seq: Some(tick_seq),
                    direction: Some(Direction::In),
                },
                payload,
            ))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}
