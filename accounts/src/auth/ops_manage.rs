//! Session listing and revocation, global sign-out, legacy bearer-token
//! rotation and the account-scoped audit view. Password, reset and email
//! verification operations live in `ops_password`; reauthentication lives in
//! `ops_reauth` and is re-exported here for callers.

use serde_json::Value;

use crate::auth::model::{SessionRecord, SessionSummary};
use crate::auth::ops::find_by_id_mut;
use crate::auth::{audit, session};
use crate::error::ApiError;
use crate::server::AccountService;

pub use crate::auth::ops_password::{
    PasswordChangeInput, change_password, request_verification, reset_confirm, reset_request,
    verify_email,
};
pub use crate::auth::ops_reauth::{ReauthInput, confirm_credentials, reauth, require_reauth};

pub fn list_sessions(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<SessionSummary>, ApiError> {
    session::list_for_account(
        &service.store,
        &session.account_id,
        Some(&session.id),
        service.now(),
    )
}

pub fn revoke_session(
    service: &AccountService,
    session: &SessionRecord,
    target_id: &str,
) -> Result<bool, ApiError> {
    let now = service.now();
    if target_id != session.id {
        require_reauth(session, now)?;
    }
    let removed = session::revoke_by_id(&service.store, &session.account_id, target_id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "session_revoked",
            Some(&session.account_id),
            if removed { "ok" } else { "not_found" },
            None,
        );
        Ok(())
    })?;
    Ok(removed)
}

pub fn revoke_other_sessions(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<usize, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    let revoked = session::revoke_others(&service.store, &session.account_id, &session.id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "sessions_revoked_others",
            Some(&session.account_id),
            "ok",
            Some(&format!("revoked={revoked}")),
        );
        Ok(())
    })?;
    Ok(revoked)
}

pub fn logout_all(service: &AccountService, session: &SessionRecord) -> Result<usize, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    let revoked = session::revoke_all_for_account(&service.store, &session.account_id)?;
    service.store.with(|data| {
        audit::record(
            &mut data.auth,
            now,
            "logout_all",
            Some(&session.account_id),
            "ok",
            Some(&format!("revoked={revoked}")),
        );
        Ok(())
    })?;
    Ok(revoked)
}

pub fn rotate_account_token(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<String, ApiError> {
    let now = service.now();
    require_reauth(session, now)?;
    let token = crate::store::random_token("hat", 32)?;
    let hash = crate::store::sha256_hex(token.as_bytes());
    service.store.with(|data| {
        let Some(account) = find_by_id_mut(data, &session.account_id) else {
            return Err(ApiError::unauthorized("the session is no longer valid"));
        };
        account.token_hash = hash;
        account.updated_at = now;
        audit::record(
            &mut data.auth,
            now,
            "account_token_rotated",
            Some(&session.account_id),
            "ok",
            None,
        );
        Ok(())
    })?;
    Ok(token)
}

pub fn account_audit(
    service: &AccountService,
    session: &SessionRecord,
) -> Result<Vec<Value>, ApiError> {
    service.store.read(|data| {
        audit::recent_for(&data.auth, &session.account_id, 200)
            .iter()
            .map(|event| event.view())
            .collect()
    })
}
