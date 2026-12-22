//! Registration response parsing for the daemon relay client.

use crate::json::{self, Json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayRegistration {
    pub endpoint: String,
    pub key_id: String,
    pub issued_at: u64,
}

pub(super) fn parse_registration(body: &str) -> Result<RelayRegistration, String> {
    let value =
        json::parse(body).map_err(|_| "the relay registration response is not JSON".to_string())?;
    let endpoint = value
        .get("endpoint")
        .and_then(Json::as_str)
        .filter(|endpoint| {
            (endpoint.starts_with("http://") || endpoint.starts_with("https://"))
                && endpoint.len() <= 4096
                && endpoint.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
        })
        .ok_or_else(|| "the relay registration response has no valid endpoint".to_string())?;
    let key_id = value
        .get("key_id")
        .and_then(Json::as_str)
        .filter(|key| !key.is_empty() && key.len() <= 32)
        .ok_or_else(|| "the relay registration response has no key id".to_string())?;
    let issued_at = value
        .get("issued_at")
        .and_then(Json::as_u64)
        .filter(|value| *value > 0)
        .ok_or_else(|| "the relay registration response has no issue time".to_string())?;
    Ok(RelayRegistration {
        endpoint: endpoint.to_string(),
        key_id: key_id.to_string(),
        issued_at,
    })
}
