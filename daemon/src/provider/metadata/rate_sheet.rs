//! Reads one model's live price and limits from a catalog entry. Two shapes are
//! read: the flat `cost.input` per million tokens of the public rate sheet, and
//! the nested `cost.text.input.price` some providers' own model lists use.

use crate::json::{self, Json};
use crate::provider::directory::RATE_SHEET_URL;
use crate::provider::http::{HttpRequest, HttpTransport};

use super::number;

const PER_MILLION: f64 = 1_000_000.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub context: u64,
    pub output: u64,
    pub prompt_per_token: f64,
    pub completion_per_token: f64,
    pub cache_read_per_token: Option<f64>,
    pub tools: bool,
    pub reasoning: bool,
    pub modalities: Vec<String>,
    pub text_out: bool,
    pub release_date: String,
}

/// The public rate sheet, fetched without any credential.
pub(super) fn fetch(transport: &dyn HttpTransport) -> Result<Json, String> {
    let response = transport.send(&HttpRequest {
        method: "GET".to_string(),
        url: RATE_SHEET_URL.to_string(),
        headers: vec![("Accept".to_string(), "application/json".to_string())],
        body: None,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "the rate sheet at {RATE_SHEET_URL} returned HTTP {}; Hutch will not guess prices",
            response.status
        ));
    }
    json::parse(&response.body)
        .map_err(|error| format!("the rate sheet at {RATE_SHEET_URL} is not JSON: {error}"))
}

/// The rate sheet's entry for a model under the first catalog id that lists it.
pub(super) fn lookup<'a>(sheet: &'a Json, catalogs: &[&str], model: &str) -> Option<&'a Json> {
    catalogs.iter().find_map(|catalog| {
        sheet
            .get(catalog)
            .and_then(|provider| provider.get("models"))
            .and_then(|models| models.get(model))
    })
}

pub(super) fn card(model: &str, entry: &Json) -> Result<Card, String> {
    let limit = entry
        .get("limit")
        .ok_or_else(|| format!("model {model} has no live limits; refusing hand-set metadata"))?;
    let context = positive(limit, "context")
        .ok_or_else(|| format!("model {model} has no live context length"))?;
    let output = positive(limit, "output")
        .ok_or_else(|| format!("model {model} has no live max output tokens"))?;
    let cost = entry
        .get("cost")
        .ok_or_else(|| format!("model {model} has no live price; Hutch will not guess one"))?;
    let (prompt, completion, cache_read) =
        prices(cost).ok_or_else(|| format!("model {model} has no live input and output price"))?;
    Ok(Card {
        context,
        output,
        prompt_per_token: prompt / PER_MILLION,
        completion_per_token: completion / PER_MILLION,
        cache_read_per_token: cache_read.map(|value| value / PER_MILLION),
        tools: tools(entry),
        reasoning: reasoning(entry),
        modalities: modalities(entry, "input"),
        text_out: text_out(entry),
        release_date: entry
            .get("release_date")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

fn positive(value: &Json, key: &str) -> Option<u64> {
    value
        .get(key)
        .and_then(Json::as_u64)
        .filter(|value| *value > 0)
}

/// The live rate sheet's cache-write price per token. A missing rate stays
/// absent, never guessed or taken from a hand-set value.
pub(super) fn cache_write_per_token(model: &str, entry: &Json) -> Result<Option<f64>, String> {
    let Some(cost) = entry.get("cost") else {
        return Ok(None);
    };
    let write = if let Some(text) = cost.get("text") {
        text.get("input")
            .and_then(|input| input.get("cache"))
            .and_then(|cache| number(cache, "write"))
    } else {
        number(cost, "cache_write")
    };
    match write {
        Some(value) if value.is_finite() && value >= 0.0 => Ok(Some(value / PER_MILLION)),
        Some(_) => Err(format!(
            "model {model} has an invalid cache_write price in the rate sheet"
        )),
        None => Ok(None),
    }
}

fn prices(cost: &Json) -> Option<(f64, f64, Option<f64>)> {
    if let Some(text) = cost.get("text") {
        let input = text.get("input")?;
        let prompt = number(input, "price")?;
        let completion = number(text.get("output")?, "price")?;
        let cache = input.get("cache").and_then(|cache| number(cache, "read"));
        return valid(prompt, completion, cache);
    }
    let prompt = number(cost, "input")?;
    let completion = number(cost, "output")?;
    valid(prompt, completion, number(cost, "cache_read"))
}

fn valid(prompt: f64, completion: f64, cache: Option<f64>) -> Option<(f64, f64, Option<f64>)> {
    let ok = |value: f64| value.is_finite() && value >= 0.0;
    if !ok(prompt) || !ok(completion) || cache.is_some_and(|value| !ok(value)) {
        return None;
    }
    Some((prompt, completion, cache))
}

fn tools(entry: &Json) -> bool {
    entry
        .get("tool_call")
        .and_then(Json::as_bool)
        .unwrap_or(false)
        || entry
            .get("capabilities")
            .and_then(|caps| caps.get("tools"))
            .and_then(|tools| tools.get("supported"))
            .and_then(Json::as_bool)
            .unwrap_or(false)
}

fn reasoning(entry: &Json) -> bool {
    if entry.get("reasoning").and_then(Json::as_bool) == Some(true) {
        return true;
    }
    if let Some(caps) = entry
        .get("capabilities")
        .and_then(|value| value.get("reasoning"))
    {
        if caps.get("supported").and_then(Json::as_bool) == Some(true) {
            return true;
        }
        if caps.get("toggle").and_then(Json::as_bool) == Some(true) {
            return true;
        }
    }
    entry
        .get("reasoning_options")
        .and_then(Json::as_array)
        .is_some_and(|options| !options.is_empty())
}

fn modalities(entry: &Json, side: &str) -> Vec<String> {
    let listed = entry
        .get("modalities")
        .and_then(|value| value.get(side))
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .filter(|value| matches!(*value, "text" | "image" | "audio" | "video"))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if listed.is_empty() {
        vec!["text".to_string()]
    } else {
        listed
    }
}

fn text_out(entry: &Json) -> bool {
    modalities(entry, "output") == ["text"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_flat_rate_sheet_shape() {
        let entry = json::parse(
            r#"{"tool_call":true,"release_date":"2026-11-02","limit":{"context":200000,"output":64000},"cost":{"input":3,"output":15,"cache_read":0.3},"modalities":{"input":["text","image"],"output":["text"]}}"#,
        )
        .expect("json");
        let card = card("m", &entry).expect("card");
        assert_eq!(card.context, 200_000);
        assert_eq!(card.output, 64_000);
        assert!((card.prompt_per_token - 0.000003).abs() < 1e-12);
        assert!((card.completion_per_token - 0.000015).abs() < 1e-12);
        assert_eq!(card.cache_read_per_token, Some(0.3 / PER_MILLION));
        assert!(card.tools && card.text_out);
        assert_eq!(card.modalities, ["text", "image"]);
    }

    #[test]
    fn reads_the_nested_models_api_shape() {
        let entry = json::parse(
            r#"{"capabilities":{"tools":{"supported":true},"reasoning":{"supported":true}},"limit":{"context":1000000,"output":128000},"cost":{"text":{"input":{"price":2,"cache":{"read":0.1}},"output":{"price":10}}}}"#,
        )
        .expect("json");
        let card = card("m", &entry).expect("card");
        assert!((card.prompt_per_token - 0.000002).abs() < 1e-12);
        assert_eq!(card.cache_read_per_token, Some(0.1 / PER_MILLION));
        assert!(card.tools && card.reasoning);
    }

    #[test]
    fn reads_rate_sheet_reasoning_options() {
        let entry = json::parse(
            r#"{"reasoning":true,"reasoning_options":[{"type":"effort","values":["low","high"]}],"tool_call":true,"limit":{"context":1000000,"output":128000},"cost":{"input":1,"output":2}}"#,
        )
        .expect("json");
        let card = card("m", &entry).expect("card");
        assert!(card.reasoning);
    }

    #[test]
    fn refuses_missing_or_negative_prices_and_limits() {
        for body in [
            r#"{"limit":{"context":1,"output":1}}"#,
            r#"{"cost":{"input":1,"output":1}}"#,
            r#"{"limit":{"context":1},"cost":{"input":1,"output":1}}"#,
            r#"{"limit":{"context":1,"output":1},"cost":{"input":-1,"output":1}}"#,
        ] {
            let entry = json::parse(body).expect("json");
            assert!(card("m", &entry).is_err(), "{body}");
        }
    }
}
