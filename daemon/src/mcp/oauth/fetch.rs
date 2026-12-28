//! HTTP for OAuth discovery, registration and token calls. Every URL goes
//! through `net_guard` like a server URL does, so a metadata document cannot
//! point Hutch at a metadata service or a private address, and nothing here
//! follows a redirect.

use std::time::Duration;

use crate::json::{self, Json};

use super::super::http_raw::http_request;
use super::super::net_guard::{admit, parse_target};

const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub json: Json,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn send(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    allow_private: bool,
) -> Result<Reply, String> {
    let target = parse_target(url)?;
    let pin = admit(&target, allow_private)?;
    let mut list: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    list.push(("Accept".to_string(), "application/json".to_string()));
    let (status, response_headers, text) =
        http_request(&pin, method, &list, body.map(str::as_bytes), TIMEOUT)?;
    let json = json::parse(text.trim()).unwrap_or(Json::Null);
    Ok(Reply {
        status,
        headers: response_headers,
        json,
    })
}

pub fn get_json(url: &str, allow_private: bool) -> Result<Reply, String> {
    send("GET", url, &[], None, allow_private)
}

pub fn post_form(url: &str, form: &str, allow_private: bool) -> Result<Reply, String> {
    let headers = [("Content-Type", "application/x-www-form-urlencoded")];
    send("POST", url, &headers, Some(form), allow_private)
}

pub fn post_json(url: &str, body: &Json, allow_private: bool) -> Result<Reply, String> {
    let headers = [("Content-Type", "application/json")];
    send(
        "POST",
        url,
        &headers,
        Some(&body.to_string()),
        allow_private,
    )
}
