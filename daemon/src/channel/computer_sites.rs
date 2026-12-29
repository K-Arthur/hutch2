//! Per-assistant allowed sites (Figma AG04, AG05): the sites an assistant's
//! browser may open when the global policy also allows them. Stored in the
//! assistant's capability grant (`bots/<id>.json` `allowed_domains`), edited
//! only by the person through the bearer-gated computer routes.

use std::net::TcpStream;
use std::sync::Arc;

use hutch_policy::{ActionClass, DomainEntry};

use crate::bots::config::{
    AllowedDomain, BotConfig, BotError, MAX_ALLOWED_DOMAINS, allowed_domains_json, load_optional,
    normalize_domain, validate_bot_id,
};
use crate::json::Json;
use crate::policy::config::PolicyFiles;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};

fn site_key(request: &Request) -> Option<&str> {
    request
        .header("idempotency-key")
        .filter(|key| key.len() >= 8)
}

fn fail(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: impl Into<String>,
) -> Result<(), String> {
    respond_problem(stream, status, Problem::new(code, message));
    Ok(())
}

/// A global policy entry covering `host`, ignoring class restrictions here
/// because `covers(Network)` is checked for the browser's own actions.
fn policy_entry<'a>(files: &'a PolicyFiles, host: &str) -> Option<&'a DomainEntry> {
    if !files.config.available {
        return None;
    }
    let host = host.to_ascii_lowercase();
    files
        .config
        .allowlists
        .domains
        .iter()
        .find(|entry| entry.covers(ActionClass::Network) && entry_covers(entry, &host))
}

fn entry_covers(entry: &DomainEntry, host: &str) -> bool {
    let value = entry.value.to_ascii_lowercase();
    if entry.include_subdomains {
        host == value || host.ends_with(&format!(".{value}"))
    } else {
        host == value
    }
}

/// The sites the assistant's capability grant holds, each with whether the
/// global policy currently allows it, or why the policy cannot be read.
pub(super) fn allowed_sites(state: &Arc<ChannelState>, bot: &BotConfig) -> (Json, Json) {
    let files = PolicyFiles::load(&state.app_data);
    let unavailable = Json::from(files.config.unavailable_reason.clone());
    let sites = Json::Array(
        bot.allowed_domains
            .iter()
            .map(|domain| site_json(&files, domain))
            .collect(),
    );
    (sites, unavailable)
}

fn site_json(files: &PolicyFiles, domain: &AllowedDomain) -> Json {
    let entry = policy_entry(files, &domain.value);
    Json::object(vec![
        ("value", Json::string(&domain.value)),
        ("include_subdomains", Json::from(domain.include_subdomains)),
        ("added_at", Json::string(&domain.added_at)),
        ("allowed_by_policy", Json::from(entry.is_some())),
        (
            "auto_allow",
            Json::from(entry.is_some_and(|entry| entry.auto_allow)),
        ),
        (
            "private",
            Json::from(entry.is_some_and(|entry| entry.private)),
        ),
        (
            "policy_include_subdomains",
            Json::from(entry.is_some_and(|entry| entry.include_subdomains)),
        ),
    ])
}

fn bot_of(state: &Arc<ChannelState>, agent: &str) -> Result<Option<BotConfig>, String> {
    load_optional(&state.app_data, agent)
}

fn access_view(state: &Arc<ChannelState>, agent: &str, bot: &BotConfig) -> Json {
    let (sites, unavailable) = allowed_sites(state, bot);
    Json::object(vec![
        ("agent_id", Json::string(agent)),
        (
            "browser",
            Json::from(super::computer::has_browser(&bot.tools)),
        ),
        ("desktop", Json::from(false)),
        ("level", Json::from(0u64)),
        ("profile", state.computer.profile(agent)),
        ("allowed_sites", sites),
        ("policy_unavailable", unavailable),
        ("outside_list", Json::string("refused")),
    ])
}

fn parse_site_body(
    body: &Json,
    allow_remove: bool,
) -> Result<(String, bool), (u16, &'static str, String)> {
    let bad = |code: &'static str, message: String| (400u16, code, message);
    let Some(fields) = body.as_object() else {
        return Err(bad("invalid_body", "send an object".to_string()));
    };
    let allowed: &[&str] = if allow_remove {
        &["value"]
    } else {
        &["value", "include_subdomains"]
    };
    if let Some((name, _)) = fields
        .iter()
        .find(|(name, _)| !allowed.contains(&name.as_str()))
    {
        return Err(bad("invalid_body", format!("unknown field {name}")));
    }
    let raw = body
        .get("value")
        .and_then(Json::as_str)
        .ok_or_else(|| bad("invalid_field", "value must be a string".to_string()))?;
    let value = normalize_domain(raw).map_err(|message| (422u16, "invalid_domain", message))?;
    let include_subdomains = match body.get("include_subdomains") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => {
            return Err(bad(
                "invalid_field",
                "include_subdomains must be true or false".to_string(),
            ));
        }
    };
    Ok((value, include_subdomains))
}

fn replay(state: &Arc<ChannelState>, agent: &str, key: &str) -> bool {
    let value = format!("computer-site:{agent}:{key}");
    state
        .bot_keys
        .lock()
        .is_ok_and(|keys| keys.contains_key(&value))
}

fn save_domains(
    state: &Arc<ChannelState>,
    agent: &str,
    domains: &[AllowedDomain],
) -> Result<(), BotError> {
    let patch = Json::object(vec![("allowed_domains", allowed_domains_json(domains))]);
    crate::bots::patch_from_json(&state.app_data, agent, &patch).map(|_| ())
}

fn fail_save(stream: &mut TcpStream, error: BotError) -> Result<(), String> {
    if error.code == "unknown_bot" {
        fail(stream, 404, "unknown_agent", error.message)
    } else {
        fail(stream, 422, error.code, error.message)
    }
}

fn with_added_site(
    existing: &[AllowedDomain],
    value: String,
    include_subdomains: bool,
) -> Result<Vec<AllowedDomain>, String> {
    let mut domains = existing.to_vec();
    if let Some(site) = domains.iter_mut().find(|site| site.value == value) {
        site.include_subdomains = include_subdomains;
        return Ok(domains);
    }
    if domains.len() >= MAX_ALLOWED_DOMAINS {
        return Err(format!(
            "an assistant may list at most {MAX_ALLOWED_DOMAINS} sites"
        ));
    }
    domains.push(AllowedDomain {
        value,
        include_subdomains,
        added_at: crate::time::now_rfc3339(),
    });
    Ok(domains)
}

/// `POST /v1/agents/{agent}/computer/sites`: adds or updates one site in the
/// assistant's capability grant. Replayed keys change nothing.
pub(super) fn add(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = site_key(request) else {
        return fail(
            stream,
            400,
            "idempotency_key_required",
            "Idempotency-Key is required",
        );
    };
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, "invalid_json", error.to_string()),
    };
    let (value, include_subdomains) = match parse_site_body(&body, false) {
        Ok(parsed) => parsed,
        Err((status, code, message)) => return fail(stream, status, code, message),
    };
    let _guard = state.scheduler_guard();
    let bot = match bot_of(state, agent) {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            return fail(
                stream,
                404,
                "unknown_agent",
                format!("no assistant {agent}"),
            );
        }
        Err(error) => return fail(stream, 502, "bot_config_unavailable", error),
    };
    if replay(state, agent, key) {
        return send(stream, 200, &access_view(state, agent, &bot));
    }
    let domains = match with_added_site(&bot.allowed_domains, value, include_subdomains) {
        Ok(domains) => domains,
        Err(message) => return fail(stream, 422, "too_many_sites", message),
    };
    if let Err(error) = save_domains(state, agent, &domains) {
        return fail_save(stream, error);
    }
    if let Ok(mut keys) = state.bot_keys.lock() {
        keys.insert(format!("computer-site:{agent}:{key}"), agent.to_string());
    }
    respond_updated(state, agent, stream)
}

fn respond_updated(
    state: &Arc<ChannelState>,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Ok(Some(updated)) = bot_of(state, agent) else {
        return fail(
            stream,
            502,
            "bot_config_unavailable",
            "the assistant config could not be read back",
        );
    };
    send(stream, 200, &access_view(state, agent, &updated))
}

/// `POST /v1/agents/{agent}/computer/sites/remove`: removes one site from
/// the assistant's capability grant. Removing a site not listed changes
/// nothing and still answers the current access view.
pub(super) fn remove(
    state: &Arc<ChannelState>,
    request: &Request,
    agent: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let Some(key) = site_key(request) else {
        return fail(
            stream,
            400,
            "idempotency_key_required",
            "Idempotency-Key is required",
        );
    };
    if validate_bot_id(agent).is_err() {
        return fail(stream, 400, "invalid_agent_id", "not an assistant id");
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, "invalid_json", error.to_string()),
    };
    let (value, _) = match parse_site_body(&body, true) {
        Ok(parsed) => parsed,
        Err((status, code, message)) => return fail(stream, status, code, message),
    };
    let _guard = state.scheduler_guard();
    let bot = match bot_of(state, agent) {
        Ok(Some(bot)) => bot,
        Ok(None) => {
            return fail(
                stream,
                404,
                "unknown_agent",
                format!("no assistant {agent}"),
            );
        }
        Err(error) => return fail(stream, 502, "bot_config_unavailable", error),
    };
    if replay(state, agent, key) {
        return send(stream, 200, &access_view(state, agent, &bot));
    }
    let mut domains = bot.allowed_domains.clone();
    let before = domains.len();
    domains.retain(|site| site.value != value);
    if domains.len() != before
        && let Err(error) = save_domains(state, agent, &domains)
    {
        return fail_save(stream, error);
    }
    if let Ok(mut keys) = state.bot_keys.lock() {
        keys.insert(format!("computer-site:{agent}:{key}"), agent.to_string());
    }
    respond_updated(state, agent, stream)
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}
