//! `GET /v1/spend`: spend aggregated from budget ticks, including private
//! runs' cost-only ticks. Private ticks contribute figures to totals, bots,
//! days, providers and action classes, and never appear as run ids or content.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::store::{
    PROVIDER_GROUPING, ProviderSpend, SpendAggregation, SpendGroup, Total, aggregate_spend,
};

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() != 2 || parts[0] != "v1" || parts[1] != "spend" {
        return None;
    }
    Some(handle(state, request, stream))
}

fn handle(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/spend"),
        );
        return Ok(());
    }
    let store = routes::store(state)?;
    let records = match store.records() {
        Ok(records) => records,
        Err(error) => return routes::fail(stream, error.to_string()),
    };
    let view = view_json(&aggregate_spend(&records));
    routes::respond(stream, 200, &view);
    Ok(())
}

fn view_json(aggregation: &SpendAggregation) -> Json {
    let classes = aggregation
        .action_classes
        .iter()
        .map(|(class, total)| {
            (
                class.as_str().to_string(),
                bucket_json("action_class", class.as_str(), total),
            )
        })
        .collect();
    Json::object(vec![
        ("available", Json::from(true)),
        ("source", Json::string("transcript_store")),
        ("provider_grouping", Json::string(PROVIDER_GROUPING)),
        ("totals", bucket_json("total", "all", &aggregation.total)),
        ("runs", groups_json(&aggregation.runs)),
        ("days", groups_json(&aggregation.days)),
        ("bots", groups_json(&aggregation.bots)),
        ("providers", providers_json(&aggregation.providers)),
        ("action_classes", Json::Object(classes)),
    ])
}

fn groups_json(groups: &[SpendGroup]) -> Json {
    Json::Array(
        groups
            .iter()
            .map(|group| bucket_json(group.scope, &group.scope_id, &group.total))
            .collect(),
    )
}

fn providers_json(providers: &[ProviderSpend]) -> Json {
    Json::Array(
        providers
            .iter()
            .map(|provider| {
                let fields =
                    Json::Array(provider.provider_fields.iter().map(Json::string).collect());
                with_field(
                    bucket_json("provider", &provider.scope_id, &provider.total),
                    "provider_fields",
                    fields,
                )
            })
            .collect(),
    )
}

fn bucket_json(scope: &str, scope_id: &str, total: &Total) -> Json {
    let known = total.pricing_available();
    Json::object(vec![
        ("scope", Json::string(scope)),
        ("scope_id", Json::string(scope_id)),
        ("limit_usd", Json::Null),
        ("spent_usd", Json::from(total.spent_usd())),
        ("amount_usd", Json::from(total.spent_usd())),
        ("known_subtotal_usd", Json::from(total.known_subtotal_usd())),
        ("remaining_usd", Json::Null),
        ("known", Json::from(known)),
        ("pricing_available", Json::from(known)),
        (
            "basis",
            Json::string(if known { "hutch_computed" } else { "unknown" }),
        ),
        ("priced_tokens", Json::from(total.priced_tokens)),
        ("unpriced_tokens", Json::from(total.unpriced_tokens)),
        ("cost_records", Json::from(total.ticks)),
        ("unpriced_records", Json::from(total.unpriced_records)),
    ])
}

fn with_field(value: Json, key: &str, extra: Json) -> Json {
    let Json::Object(mut entries) = value else {
        return value;
    };
    entries.push((key.to_string(), extra));
    Json::Object(entries)
}
