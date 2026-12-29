//! `/v1/setup/subscriptions` routes: the plan-subscription catalog, the
//! ChatGPT sign-in attempt, plan keys for OpenCode Go and Command Code,
//! connection checks, and sign-out. Claude answers with its prohibition.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::setup::{self, SetupError};
use crate::subscription::catalog::{self, Entry, Method};
use crate::subscription::config::Deps;
use crate::subscription::{account, plan_key, responses};

use super::routes::respond;
use super::setup::{fail, not_allowed, not_found, parse_body};
use super::{ChannelState, http};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    let method = request.method.as_str();
    let Some(id) = rest.first() else {
        return match method {
            "GET" => answer(stream, list(state)),
            _ => not_allowed(stream),
        };
    };
    let Some(entry) = catalog::find(id) else {
        return not_found(stream);
    };
    if entry.method == Method::Prohibited && !(rest.len() == 1 && method == "GET") {
        return fail(stream, prohibited(&entry));
    }
    let deps = Deps::system_for(&state.app_data);
    match (rest.get(1).copied(), rest.len(), method) {
        (None, 1, "GET") => answer(stream, describe(state, &deps, &entry)),
        (None, 1, "DELETE") => answer(stream, sign_out(state, &deps, &entry)),
        (Some("sign-in"), 2, "POST") if entry.method == Method::OAuth => {
            let body = match body_of(request) {
                Ok(body) => body,
                Err(error) => return fail(stream, error),
            };
            answer(stream, start_sign_in(state, &deps, &body))
        }
        (Some("sign-in"), 2, "DELETE") if entry.method == Method::OAuth => {
            let cancelled = state.subscriptions.cancel();
            answer(
                stream,
                Ok(Json::object(vec![("cancelled", Json::Bool(cancelled))])),
            )
        }
        (Some("key"), 2, "POST") if entry.method == Method::PlanKey => {
            let body = match body_of(request) {
                Ok(body) => body,
                Err(error) => return fail(stream, error),
            };
            answer(stream, connect_key(state, &deps, &entry, &body))
        }
        (Some("check"), 2, "POST") => {
            let body = match body_of(request) {
                Ok(body) => body,
                Err(error) => return fail(stream, error),
            };
            answer(stream, check(state, &deps, &entry, &body))
        }
        (Some("sign-in" | "key" | "check") | None, _, _) => not_allowed(stream),
        _ => not_found(stream),
    }
}

fn answer(stream: &mut TcpStream, result: Result<Json, SetupError>) -> Result<(), String> {
    match result {
        Ok(view) => {
            respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, error),
    }
}

fn body_of(request: &http::Request) -> Result<Json, SetupError> {
    if request.body.is_empty() {
        return Ok(Json::object(Vec::new()));
    }
    parse_body(request).map_err(|problem| SetupError::invalid("invalid_json", problem.message))
}

fn list(state: &ChannelState) -> Result<Json, SetupError> {
    let deps = Deps::system_for(&state.app_data);
    let items = catalog::entries()
        .iter()
        .map(|entry| {
            let status = status_of(state, &deps, entry).ok().flatten();
            entry.to_json(status)
        })
        .collect();
    Ok(Json::object(vec![("subscriptions", Json::Array(items))]))
}

fn describe(state: &ChannelState, deps: &Deps, entry: &Entry) -> Result<Json, SetupError> {
    let status = status_of(state, deps, entry)?;
    let mut view = entry.to_json(status);
    if entry.method == Method::OAuth
        && let (Json::Object(entries), Some(attempt)) = (&mut view, state.subscriptions.view())
    {
        entries.push(("sign_in".to_string(), attempt.to_json()));
    }
    Ok(view)
}

fn status_of(state: &ChannelState, deps: &Deps, entry: &Entry) -> Result<Option<Json>, SetupError> {
    match entry.method {
        Method::OAuth => {
            account::status(&state.app_data, deps).map(|status| Some(status.to_json()))
        }
        Method::PlanKey => {
            let provider = plan_provider(entry)?;
            plan_key::status(&state.app_data, deps, &provider).map(|status| Some(status.to_json()))
        }
        Method::Prohibited => Ok(None),
    }
}

fn start_sign_in(state: &ChannelState, deps: &Deps, body: &Json) -> Result<Json, SetupError> {
    setup::allow_fields(body, &["new_account"])?;
    let new_account = flag(body, "new_account")?;
    let attempt = state
        .subscriptions
        .start(&state.app_data, deps, new_account)?;
    Ok(attempt.to_json())
}

fn connect_key(
    state: &Arc<ChannelState>,
    deps: &Deps,
    entry: &Entry,
    body: &Json,
) -> Result<Json, SetupError> {
    setup::allow_fields(body, &["key", "account_id", "label"])?;
    let raw = setup::required_text(body, "key")?;
    let account_id = setup::text(body, "account_id")?
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(id) = account_id {
        crate::provider::auth::validate_account_id(id)
            .map_err(|error| SetupError::invalid("invalid_account_id", error))?;
    }
    let label = setup::text(body, "label")?;
    let provider = plan_provider(entry)?;
    let (key, listed) = plan_key::verify(deps, &provider, raw)?;
    let profile = setup::catalog::hosted(provider.id)?;
    let store = super::routes::store(state)
        .map_err(|message| SetupError::unavailable("store_error", message))?;
    let outcome = setup::provider::connect_hosted_account(
        &state.app_data,
        store,
        profile,
        &key,
        None,
        Arc::clone(&deps.transport),
        Arc::clone(&deps.credentials),
        account_id,
        label,
    )?;
    let reference = match account_id {
        Some(id) => crate::provider::auth::account_credential_ref(provider.id, id),
        None => plan_key::credential_ref(&provider),
    };
    plan_key::keep_at(
        &state.app_data,
        deps,
        &provider,
        &key,
        &reference,
        account_id,
        label,
    )?;
    let key_ref = outcome.key_ref.clone().unwrap_or(reference);
    Ok(Json::object(vec![
        ("connected", Json::Bool(true)),
        ("provider", Json::string(provider.id)),
        ("key_ref", Json::string(key_ref)),
        ("model", Json::from(outcome.model.clone())),
        (
            "models",
            Json::Array(listed.iter().map(Json::string).collect()),
        ),
        ("test_run", Json::from(outcome.test_run.clone())),
    ]))
}

fn sign_out(state: &ChannelState, deps: &Deps, entry: &Entry) -> Result<Json, SetupError> {
    if entry.method == Method::PlanKey {
        let provider = plan_provider(entry)?;
        let removed = plan_key::disconnect(&state.app_data, deps, &provider)?;
        setup::provider::clear_connected_marker(&state.app_data, provider.id)?;
        return Ok(Json::object(vec![
            ("signed_out", Json::Bool(removed)),
            ("revoked", Json::Bool(false)),
            (
                "note",
                Json::string(format!(
                    "Hutch forgot the key; delete it at {} to revoke it",
                    provider.key_page
                )),
            ),
        ]));
    }
    state.subscriptions.cancel();
    let outcome = account::sign_out(&state.app_data, deps)?;
    Ok(Json::object(vec![
        ("signed_out", Json::Bool(outcome.was_signed_in)),
        ("revoked", Json::Bool(outcome.revoked)),
        ("revoke_error", Json::from(outcome.revoke_error)),
    ]))
}

fn check(
    state: &ChannelState,
    deps: &Deps,
    entry: &Entry,
    body: &Json,
) -> Result<Json, SetupError> {
    setup::allow_fields(body, &["test", "model"])?;
    let run_test = flag(body, "test")?;
    let model = setup::text(body, "model")?.map(str::to_string);
    if entry.method == Method::PlanKey {
        return check_plan_key(deps, entry, run_test, model);
    }
    let token = account::access_token(&state.app_data, deps)?;
    let status = account::status(&state.app_data, deps)?;
    if !status.plan_usage() {
        return Err(SetupError::new(
            "plan_scope_missing",
            403,
            "the sign-in did not grant ChatGPT plan usage; sign in again and approve plan usage",
        ));
    }
    let models = responses::models(deps, &token)?;
    let first = models.first().map(|model| model.slug.clone());
    let test = match (run_test, model.or(first)) {
        (true, Some(model)) => Some(test_json(&model, responses::test(deps, &token, &model)?)),
        (true, None) => return Err(no_model()),
        (false, _) => None,
    };
    let listed = models
        .iter()
        .map(|model| {
            Json::object(vec![
                ("id", Json::string(&model.slug)),
                ("display_name", Json::string(&model.display_name)),
            ])
        })
        .collect();
    Ok(Json::object(vec![
        ("plan_usage", Json::Bool(true)),
        ("models", Json::Array(listed)),
        ("test", test.unwrap_or(Json::Null)),
    ]))
}

fn check_plan_key(
    deps: &Deps,
    entry: &Entry,
    run_test: bool,
    model: Option<String>,
) -> Result<Json, SetupError> {
    let provider = plan_provider(entry)?;
    let key = plan_key::stored_key(deps, &provider)?;
    let models = plan_key::models(deps, &provider, &key)?;
    let usage = plan_key::usage(deps, &provider, &key)?;
    let test = match (run_test, model.or_else(|| models.first().cloned())) {
        (true, Some(model)) => Some(test_json(
            &model,
            plan_key::test(deps, &provider, &key, &model)?,
        )),
        (true, None) => return Err(no_model()),
        (false, _) => None,
    };
    Ok(Json::object(vec![
        ("plan_usage", Json::Bool(true)),
        (
            "models",
            Json::Array(models.iter().map(Json::string).collect()),
        ),
        ("usage", usage.unwrap_or(Json::Null)),
        ("test", test.unwrap_or(Json::Null)),
    ]))
}

fn test_json(model: &str, reply: String) -> Json {
    Json::object(vec![
        ("model", Json::string(model)),
        ("completed", Json::Bool(true)),
        ("reply", Json::string(reply)),
    ])
}

fn flag(body: &Json, name: &str) -> Result<bool, SetupError> {
    match body.get(name) {
        None | Some(Json::Null) => Ok(false),
        Some(value) => value.as_bool().ok_or_else(|| {
            SetupError::invalid("invalid_field", format!("{name} must be true or false"))
        }),
    }
}

fn plan_provider(entry: &Entry) -> Result<plan_key::PlanProvider, SetupError> {
    plan_key::provider(entry.id).ok_or_else(|| {
        SetupError::invalid(
            "unknown_subscription",
            format!("{} has no plan key", entry.id),
        )
    })
}

fn prohibited(entry: &Entry) -> SetupError {
    SetupError::new(
        "route_prohibited",
        403,
        entry
            .reason
            .unwrap_or("this subscription cannot be connected"),
    )
}

fn no_model() -> SetupError {
    SetupError::invalid("no_model", "the plan lists no models to test; pass a model")
}
