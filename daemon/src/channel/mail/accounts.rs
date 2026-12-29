//! Mail account, provider-catalogue, IMAP validation and OAuth routes.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::mail::types::{MailError, ProviderKind};

use super::super::ChannelState;
use super::super::http;
use super::{idempotency_key, parse_body, parse_id, remember, replay, respond_result};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["providers"]) => Some(respond_result(
            stream,
            200,
            Ok(crate::mail::profile::catalog(&*state.mail.credentials)),
        )),
        ("PUT", ["providers", provider, "app"]) => Some(app_put(state, provider, request, stream)),
        ("DELETE", ["providers", provider, "app"]) => {
            Some(provider_action(state, provider, stream, false))
        }
        ("GET", ["accounts"]) => Some(respond_result(
            stream,
            200,
            crate::mail::accounts::list_json(&state.mail),
        )),
        ("POST", ["accounts"]) => Some(create(state, request, stream)),
        ("POST", ["accounts", "imap", "test"]) => Some(imap_test(state, request, stream)),
        ("POST", ["accounts", "imap"]) => Some(imap_save(state, request, stream)),
        ("GET", ["accounts", id]) => Some(account_show(state, id, stream)),
        ("PATCH", ["accounts", id]) => Some(account_patch(state, id, request, stream)),
        ("DELETE", ["accounts", id]) => Some(disconnect(state, id, request, stream)),
        ("GET", ["accounts", id, "status"]) => Some(account_show(state, id, stream)),
        ("POST", ["accounts", id, "test"]) => Some(account_test(state, id, request, stream)),
        ("POST", ["accounts", id, "default"]) => Some(set_default(state, id, request, stream)),
        ("POST", ["accounts", id, "oauth", "start"]) => {
            Some(oauth_start(state, id, request, stream))
        }
        ("GET", ["accounts", id, "folders"]) => Some(folders(state, id, stream)),
        ("GET", ["accounts", id, "send-as"]) => Some(send_as(state, id, stream)),
        ("GET", ["oauth", attempt]) => Some(oauth_status(state, attempt, stream)),
        ("POST", ["oauth", attempt, "cancel"]) => Some(oauth_cancel(state, attempt, stream)),
        _ => None,
    }
}

fn provider_kind(value: &str) -> Result<ProviderKind, MailError> {
    ProviderKind::parse(value).ok_or_else(|| {
        MailError::new(
            400,
            "invalid_provider",
            "provider must be gmail, microsoft365 or imap_smtp",
        )
    })
}

fn app_put(
    state: &Arc<ChannelState>,
    provider: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let provider = match provider_kind(provider) {
        Ok(provider) => provider,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    respond_result(
        stream,
        200,
        crate::mail::apps::put(&*state.mail.credentials, provider, &body),
    )
}

fn provider_action(
    state: &Arc<ChannelState>,
    provider: &str,
    stream: &mut TcpStream,
    put: bool,
) -> Result<(), String> {
    let provider = match provider_kind(provider) {
        Ok(provider) => provider,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = if put {
        Err(MailError::new(400, "invalid_request", "PUT the app body"))
    } else {
        crate::mail::apps::remove(&*state.mail.credentials, provider)
    };
    respond_result(stream, 200, result)
}

fn create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::accounts::create_record(&state.mail, &body);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 201, result)
}

fn imap_test(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::providers::imap_validate(&state.mail, &body);
    respond_result(stream, 200, result)
}

fn imap_save(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let config = match crate::mail::providers::imap_config_from_payload(&body) {
        Ok(config) => config,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let validation = match crate::mail::providers::imap_validate(&state.mail, &body) {
        Ok(value) => value,
        Err(error) => return respond_result(stream, error.status, Err(error)),
    };
    let result = super::imap::save(state, &config, &validation);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 201, result)
}

fn account_show(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let id = match parse_id(id, "account_not_found", "account") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let result = crate::mail::accounts::find(&state.mail, id)
        .map(|account| crate::mail::accounts::account_view(&*state.mail.credentials, &account));
    respond_result(stream, 200, result)
}

fn account_patch(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let default = body.get("is_default").and_then(Json::as_bool);
    let unknown = body
        .as_object()
        .map(|entries| entries.iter().any(|(key, _)| key != "is_default"))
        .unwrap_or(true);
    if unknown || default.is_none() {
        return respond_result(
            stream,
            400,
            Err(MailError::bad_request(
                "PATCH account accepts only is_default: true",
            )),
        );
    }
    if default == Some(true) {
        set_default(state, id, request, stream)
    } else {
        respond_result(
            stream,
            400,
            Err(MailError::bad_request(
                "use POST /accounts/{id}/default to select a default",
            )),
        )
    }
}

fn set_default(
    state: &Arc<ChannelState>,
    id: &str,
    _request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_id(id, "account_not_found", "account") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    respond_result(
        stream,
        200,
        crate::mail::accounts::set_default(&state.mail, id),
    )
}

fn account_test(
    state: &Arc<ChannelState>,
    id: &str,
    _request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_id(id, "account_not_found", "account") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    respond_result(
        stream,
        200,
        crate::mail::account_status::test(&state.mail, id),
    )
}

fn disconnect(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = idempotency_key(request);
    if let Some(done) = replay(state, key.as_deref(), stream) {
        return done;
    }
    let id = match parse_id(id, "account_not_found", "account") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let result = crate::mail::accounts::disconnect(&state.mail, id);
    if let Ok(ref value) = result {
        remember(state, key.as_deref(), value);
    }
    respond_result(stream, 200, result)
}

fn oauth_start(
    state: &Arc<ChannelState>,
    id: &str,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let id = match parse_id(id, "account_not_found", "account") {
        Ok(id) => id,
        Err(error) => return respond_result(stream, 404, Err(error)),
    };
    let body = match parse_body(request, true) {
        Ok(body) => body,
        Err(error) => return respond_result(stream, 400, Err(error)),
    };
    let result = crate::mail::oauth::start(&state.mail, id, &body);
    respond_result(stream, 201, result)
}

fn oauth_status(
    state: &Arc<ChannelState>,
    attempt: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    respond_result(
        stream,
        200,
        crate::mail::oauth::status(&state.mail, attempt),
    )
}

fn oauth_cancel(
    state: &Arc<ChannelState>,
    attempt: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    respond_result(
        stream,
        200,
        crate::mail::oauth::cancel(&state.mail, attempt),
    )
}

fn folders(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let account = match crate::mail::accounts::find(&state.mail, id) {
        Ok(account) => account,
        Err(error) => return respond_result(stream, error.status, Err(error)),
    };
    respond_result(
        stream,
        200,
        crate::mail::providers::folders(&state.mail, &account),
    )
}

fn send_as(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let account = match crate::mail::accounts::find(&state.mail, id) {
        Ok(account) => account,
        Err(error) => return respond_result(stream, error.status, Err(error)),
    };
    let result = crate::mail::providers::send_as(&state.mail, &account).map(|mut value| {
        if let Json::Object(entries) = &mut value {
            entries.push((
                "account_id".to_string(),
                Json::string(account.get("id").and_then(Json::as_str).unwrap_or("")),
            ));
        }
        value
    });
    respond_result(stream, 200, result)
}
