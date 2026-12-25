//! Disconnect: ask the provider to revoke the grant, then forget the account.
//! A provider that cannot be reached must not trap the user in a connected
//! state, so the local tokens are always removed and the revoke outcome is
//! reported next to the removal instead of being swallowed.

use crate::json::Json;
use crate::studio::StudioService;
use crate::studio::publisher::adapter_for_platform_name;
use crate::studio::util::RouteError;

use super::{delete_account, find_account, load_token};

fn revoke_outcome(service: &StudioService, account: &Json) -> Json {
    let platform = account
        .get("platform")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let Ok(adapter) = adapter_for_platform_name(platform) else {
        return outcome(false, false, Some("this platform has no revoke endpoint"));
    };
    let token = match load_token(service, account) {
        Ok(Some(token)) => token,
        Ok(None) => return outcome(false, false, Some("no usable token to revoke")),
        Err((_, _, message)) => return outcome(false, false, Some(&message)),
    };
    match adapter.revoke(&token, service.transport.as_ref()) {
        Ok(()) => outcome(true, true, None),
        Err(failure) => outcome(true, false, Some(&service.scrub_text(&failure.message))),
    }
}

fn outcome(attempted: bool, revoked: bool, reason: Option<&str>) -> Json {
    Json::object(vec![
        ("attempted", Json::from(attempted)),
        ("revoked", Json::from(revoked)),
        ("error", reason.map_or(Json::Null, Json::string)),
    ])
}

pub fn disconnect_account(service: &StudioService, account_id: &str) -> Result<Json, RouteError> {
    let account = find_account(service, account_id)?;
    let revoke = revoke_outcome(service, &account);
    let mut removed = delete_account(service, account_id)?;
    crate::studio::util::set(&mut removed, "revoke", revoke);
    Ok(removed)
}
