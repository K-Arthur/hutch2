use crate::json::Json;

use super::shape::{
    require, require_bool, require_const, require_enum, require_integer, require_nonempty,
    require_nullable_number, require_nullable_string, require_number, require_object,
    require_string,
};

pub(super) fn validate_money(money: &Json, context: &str) -> Result<(), String> {
    require_object(money, context)?;
    let known = require_bool(money, "known", context)?;
    let amount = require(money, "amount_usd", context)?;
    if known {
        if amount.as_f64().is_none_or(|value| value < 0.0) {
            return Err(format!(
                "{context}: known money needs a non-negative amount"
            ));
        }
    } else if !matches!(amount, Json::Null) {
        return Err(format!("{context}: unknown money must carry a null amount"));
    }
    require_enum(
        money,
        "basis",
        &["hutch_computed", "provider_reported", "unknown"],
        context,
    )?;
    Ok(())
}

pub(super) fn validate_receipt(receipt: &Json) -> Result<(), String> {
    let context = "receipt";
    require_object(receipt, context)?;
    require_nonempty(receipt, "receipt_id", context)?;
    require_enum(receipt, "kind", &["denial", "execution"], context)?;
    require_string(receipt, "tool_call_id", context)?;
    require_nullable_string(receipt, "approval_id", context)?;
    require_enum(
        receipt,
        "outcome",
        &["executed", "denied", "failed"],
        context,
    )?;
    require_nullable_string(receipt, "command", context)?;
    require_nullable_string(receipt, "target", context)?;
    require_nullable_string(receipt, "output", context)?;
    require_bool(receipt, "output_truncated", context)?;
    require_string(receipt, "recorded_at", context)?;
    require_enum(receipt, "source_form", &["standalone", "embedded"], context)?;
    Ok(())
}

pub(super) fn validate_cost_record(cost: &Json) -> Result<(), String> {
    let context = "cost";
    require_object(cost, context)?;
    require_nonempty(cost, "cost_id", context)?;
    require_const(cost, "basis", "hutch_computed", context)?;
    require_nullable_string(cost, "generation_id", context)?;
    require_nullable_string(cost, "serving_endpoint", context)?;
    require_string(cost, "model", context)?;
    require_string(cost, "provider", context)?;
    for key in [
        "input_tokens",
        "output_tokens",
        "cached_input_tokens",
        "total_tokens",
        "priced_tokens",
        "unpriced_tokens",
    ] {
        require_integer(cost, key, 0, context)?;
    }
    validate_cache_write_cost(cost, context)?;
    let available = require_bool(cost, "pricing_available", context)?;
    validate_unit_prices(require(cost, "unit_prices", context)?)?;
    let computed = require(cost, "computed_usd", context)?;
    if available {
        if computed.as_f64().is_none_or(|value| value < 0.0) {
            return Err("cost: priced cost needs a non-negative computed_usd".to_string());
        }
    } else if !matches!(computed, Json::Null) {
        return Err("cost: unpriced cost must carry a null computed_usd".to_string());
    }
    require_nullable_number(cost, "provider_cost_usd", context)?;
    require_enum(
        cost,
        "reconciliation",
        &["pending", "matched", "mismatch", "unavailable"],
        context,
    )?;
    Ok(())
}

fn validate_cache_write_cost(cost: &Json, context: &str) -> Result<(), String> {
    match cost.get("cache_write_input_tokens") {
        None => {}
        Some(Json::Int(value)) if *value >= 0 => {}
        Some(_) => {
            return Err(format!(
                "{context}: cache_write_input_tokens must be a non-negative integer"
            ));
        }
    }
    match cost.get("cache_write_rate_per_token") {
        None | Some(Json::Null) => {}
        Some(Json::Int(value)) if *value >= 0 => {}
        Some(Json::Float(value)) if value.is_finite() && *value >= 0.0 => {}
        Some(_) => {
            return Err(format!(
                "{context}: cache_write_rate_per_token must be non-negative or null"
            ));
        }
    }
    Ok(())
}

fn validate_unit_prices(prices: &Json) -> Result<(), String> {
    if matches!(prices, Json::Null) {
        return Ok(());
    }
    require_object(prices, "unit_prices")?;
    for key in ["prompt", "completion", "cache_read"] {
        require_number(prices, key, 0.0, "unit_prices")?;
    }
    Ok(())
}

pub(super) fn validate_cost_summary(summary: &Json) -> Result<(), String> {
    let context = "cost_summary";
    require_object(summary, context)?;
    let total = require(summary, "run_total_usd", context)?;
    let available = require_bool(summary, "pricing_available", context)?;
    if available {
        if total.as_f64().is_none_or(|value| value < 0.0) {
            return Err("cost_summary: priced summary needs a total".to_string());
        }
    } else if !matches!(total, Json::Null) {
        return Err("cost_summary: unpriced summary must have a null total".to_string());
    }
    require_integer(summary, "priced_tokens", 0, context)?;
    require_integer(summary, "unpriced_tokens", 0, context)?;
    Ok(())
}
