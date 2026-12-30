//! `POST /hooks/<path>`: the one route reached without the daemon's bearer
//! token. The caller must present the trigger's own hook token in the
//! `X-Hutch-Hook-Token` header; it fires only the triggers that token was
//! issued for.
//!
//! Order of checks: method, a token in the query (refused so it never lands
//! in a log or a history), the per-path rate limit, the 64 KB size cap, the
//! token, the private flag, then the `Idempotency-Key`. Each answered call to
//! a path that has a webhook trigger leaves a `webhook delivery` record;
//! calls over the rate limit and calls to paths no trigger uses do not, so a
//! caller cannot fill the record store.

use std::net::TcpStream;
use std::sync::Arc;
use std::time::Instant;

use crate::hooks::{self, tokens};
use crate::json::Json;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};

pub(super) const PREFIX: &str = "/hooks/";
const MAX_KEY_LEN: usize = 200;

struct Delivery<'a> {
    path: String,
    received_at: String,
    bytes: usize,
    request: &'a Request,
}

impl Delivery<'_> {
    fn entry(&self, status: &str, http_status: u16, extra: Vec<(&'static str, Json)>) -> Json {
        let mut entries = vec![
            ("path", Json::string(&self.path)),
            ("route", Json::string("hooks")),
            ("received_at", Json::string(&self.received_at)),
            ("status", Json::string(status)),
            ("http_status", Json::from(http_status)),
            ("bytes", Json::from(self.bytes)),
        ];
        if let Some(key) = idempotency_key(self.request) {
            let digest = crate::sha256::sha256_hex(key.as_bytes());
            entries.push(("idempotency_key_sha256", Json::string(digest)));
        }
        entries.extend(extra);
        Json::object(entries)
    }
}

fn idempotency_key(request: &Request) -> Option<&str> {
    request
        .header("idempotency-key")
        .map(str::trim)
        .filter(|key| !key.is_empty() && key.len() <= MAX_KEY_LEN)
}

pub(super) fn serve(state: &Arc<ChannelState>, request: &Request, stream: &mut TcpStream) {
    if request.method != "POST" {
        respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use POST for a hook"),
        );
        return;
    }
    let path = tokens::normalize(&request.path[PREFIX.len() - 1..]);
    if path == "/" {
        respond_problem(stream, 404, Problem::new("not_found", "no hook path"));
        return;
    }
    let delivery = Delivery {
        path,
        received_at: crate::time::now_rfc3339(),
        bytes: request.body.len(),
        request,
    };
    // The idempotency check, the dispatch and the accepted delivery record
    // share the scheduler lock, so two calls with one key cannot both fire.
    let outcome = {
        let _guard = state.scheduler_guard();
        let outcome = answer(state, &delivery);
        if let Some(entry) = outcome.2.clone()
            && let Err(error) = crate::scheduler::hook_deliveries::record(state, entry)
        {
            eprintln!("hutch hooks: cannot record a delivery: {error}");
        }
        outcome
    };
    let (status, body, _) = outcome;
    match body {
        Ok(value) => respond(stream, status, &value),
        Err(problem) => respond_problem(stream, status, problem),
    }
}

type Answer = (u16, Result<Json, Problem>, Option<Json>);

fn refuse(delivery: &Delivery<'_>, status: u16, code: &str, message: &str, record: bool) -> Answer {
    let entry =
        record.then(|| delivery.entry("rejected", status, vec![("code", Json::string(code))]));
    (status, Err(Problem::new(code, message)), entry)
}

fn answer(state: &Arc<ChannelState>, delivery: &Delivery<'_>) -> Answer {
    let request = delivery.request;
    let known = path_in_use(state, &delivery.path);
    if request.query.iter().any(|(key, _)| key.contains("token")) {
        let message = "send the hook token in the X-Hutch-Hook-Token header, never in the URL";
        return refuse(delivery, 400, "token_in_query", message, known);
    }
    if let Err(wait) = state
        .hook_limits
        .admit(&delivery.path, hooks::PER_MINUTE, Instant::now())
    {
        let message = format!(
            "more than {} calls a minute; try again in {wait} s",
            hooks::PER_MINUTE
        );
        let problem = Problem::new("rate_limited", message)
            .retryable(true)
            .with_details(Json::object(vec![(
                "retry_after_seconds",
                Json::from(wait),
            )]));
        return (429, Err(problem), None);
    }
    if request.body.len() > hooks::MAX_BODY_BYTES {
        let message = "a hook body may be at most 64 KB";
        return refuse(delivery, 413, "payload_too_large", message, known);
    }
    let Ok(body) = std::str::from_utf8(&request.body) else {
        return refuse(
            delivery,
            400,
            "invalid_body",
            "a hook body must be UTF-8",
            known,
        );
    };
    let holders = match presented(state, request, &delivery.path) {
        Ok(holders) => holders,
        Err((status, code, message)) => return refuse(delivery, status, code, message, known),
    };
    if let Err(problem) = super::automation::private_refusal(body) {
        let entry = delivery.entry("rejected", 400, vec![("code", Json::string(&problem.code))]);
        return (400, Err(problem), Some(entry));
    }
    accept(state, delivery, body, &holders)
}

fn path_in_use(state: &Arc<ChannelState>, path: &str) -> bool {
    let bots = crate::bots::config::list(&state.app_data)
        .map(|bots| {
            bots.iter().any(|bot| {
                bot.triggers.iter().any(|trigger| {
                    matches!(trigger, crate::bots::triggers::EventTrigger::Webhook { path: own }
                        if tokens::normalize(own) == path)
                })
            })
        })
        .unwrap_or(false);
    if bots {
        return true;
    }
    crate::routines::store::list(&state.app_data)
        .map(|routines| {
            routines.iter().any(|routine| {
                routine.triggers.iter().any(|trigger| {
                    matches!(trigger, crate::routines::model::RoutineTrigger::Webhook { path: own }
                        if own == path)
                })
            })
        })
        .unwrap_or(false)
}

/// The targets whose token the caller sent. The same answer for an unknown
/// path and a wrong token, so a caller learns nothing about paths.
fn presented(
    state: &Arc<ChannelState>,
    request: &Request,
    path: &str,
) -> Result<Vec<tokens::HookTarget>, (u16, &'static str, &'static str)> {
    let Some(candidate) = request.header(hooks::TOKEN_HEADER).map(str::trim) else {
        return Err((
            401,
            "hook_token_required",
            "send the hook token in X-Hutch-Hook-Token",
        ));
    };
    match tokens::target_holders(&state.app_data, path, candidate) {
        Ok(holders) if !holders.is_empty() => Ok(holders),
        Ok(_) => Err((
            401,
            "invalid_hook_token",
            "the hook token is not valid for this path",
        )),
        Err(error) => {
            eprintln!("hutch hooks: cannot read hook tokens: {error}");
            Err((
                503,
                "hook_tokens_unavailable",
                "hook tokens cannot be read; try again later",
            ))
        }
    }
}

fn accept(
    state: &Arc<ChannelState>,
    delivery: &Delivery<'_>,
    body: &str,
    holders: &[tokens::HookTarget],
) -> Answer {
    let now = &delivery.received_at;
    if let Some(answer) = duplicate(state, delivery) {
        return answer;
    }
    match crate::scheduler::webhook_received_locked(state, &delivery.path, body, now, Some(holders))
    {
        Ok(result) => {
            let matched = result.get("matched").cloned().unwrap_or(Json::from(0u64));
            let results = result
                .get("results")
                .cloned()
                .unwrap_or(Json::Array(Vec::new()));
            let agents = Json::Array(
                holders
                    .iter()
                    .filter(|target| target.kind == tokens::TARGET_BOT)
                    .map(|target| Json::string(&target.id))
                    .collect(),
            );
            let routines = Json::Array(
                holders
                    .iter()
                    .filter(|target| target.kind == tokens::TARGET_ROUTINE)
                    .map(|target| Json::string(&target.id))
                    .collect(),
            );
            let entry = delivery.entry(
                "accepted",
                202,
                vec![
                    ("agents", agents),
                    ("routines", routines),
                    ("matched", matched.clone()),
                    ("results", results.clone()),
                ],
            );
            let answer = Json::object(vec![
                ("accepted", Json::from(true)),
                ("matched", matched),
                ("results", results),
            ]);
            (202, Ok(answer), Some(entry))
        }
        Err(error) => {
            let entry = delivery.entry(
                "failed",
                502,
                vec![("code", Json::string("trigger_failed"))],
            );
            (502, Err(Problem::new("trigger_failed", error)), Some(entry))
        }
    }
}

/// The answer for a repeated `Idempotency-Key`, if this is one.
fn duplicate(state: &Arc<ChannelState>, delivery: &Delivery<'_>) -> Option<Answer> {
    let key = idempotency_key(delivery.request)?;
    let digest = crate::sha256::sha256_hex(key.as_bytes());
    let records = state.store.scheduler_records();
    let now_epoch = crate::scheduler::parse_utc(&delivery.received_at).unwrap_or(0);
    let first = crate::scheduler::hook_deliveries::duplicate_of(
        &records,
        &delivery.path,
        &digest,
        now_epoch,
        hooks::IDEMPOTENCY_SECONDS,
    )?;
    let first_at = first.get("received_at").cloned().unwrap_or(Json::Null);
    let answer = Json::object(vec![
        ("duplicate", Json::from(true)),
        ("first_received_at", first_at.clone()),
    ]);
    let entry = delivery.entry("duplicate", 200, vec![("first_received_at", first_at)]);
    Some((200, Ok(answer), Some(entry)))
}
