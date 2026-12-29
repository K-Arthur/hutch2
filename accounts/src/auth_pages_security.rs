//! Account page security cards: password change, email change, sessions,
//! household devices, legacy token rotation, audit history and account
//! deletion. Every destructive action states what stops, what stays and how to
//! undo, and uses a danger button.

use crate::auth_pages_account::{AccountPageData, mfa_fields};
use crate::auth_pages_style::{escape, format_utc};

pub fn security_cards(data: &AccountPageData<'_>) -> String {
    let mut out = String::new();
    out.push_str(&password_card(data));
    out.push_str(&email_card(data));
    out.push_str(&sessions_card(data));
    out.push_str(&devices_card(data));
    out.push_str(&token_card(data));
    out.push_str(&audit_card(data));
    out.push_str(&delete_card(data));
    out
}

fn csrf_input(csrf: &str) -> String {
    format!(
        r#"<input type="hidden" name="csrf_token" value="{}">"#,
        escape(csrf)
    )
}

fn password_card(data: &AccountPageData<'_>) -> String {
    format!(
        r#"<section class="card" data-password-card>
  <h2>Password</h2>
  <p class="muted">Changing your password signs out every session, including this one, and keeps two-step verification on.</p>
  <form method="POST" action="/web/password/change">
    {csrf}
    <label>Current password <input type="password" name="current_password" autocomplete="current-password" required></label>
    <label>New password <input type="password" name="new_password" autocomplete="new-password" minlength="12" maxlength="256" required></label>
    {mfa}
    <button type="submit" class="secondary">Change password</button>
  </form>
</section>"#,
        csrf = csrf_input(data.csrf),
        mfa = mfa_fields(data.mfa_enabled)
    )
}

fn email_card(data: &AccountPageData<'_>) -> String {
    format!(
        r#"<section class="card" data-email-card>
  <h2>Email address</h2>
  <p class="muted">We send a confirmation link to the new address. The old address stays active until you confirm, and confirming signs out every session.</p>
  <form method="POST" action="/web/email/change">
    {csrf}
    <label>New email <input type="email" name="new_email" autocomplete="email" required></label>
    <button type="submit" class="secondary">Send confirmation link</button>
  </form>
</section>"#,
        csrf = csrf_input(data.csrf)
    )
}

fn sessions_card(data: &AccountPageData<'_>) -> String {
    let mut items = String::new();
    for session in data.sessions {
        let control = if session.current {
            r#"<span class="state ok">This session</span>"#.to_string()
        } else {
            format!(
                r#"<form method="POST" action="/web/sessions/revoke" class="inline">
  {csrf}
  <input type="hidden" name="session_id" value="{id}">
  <button type="submit" class="secondary">Revoke</button>
</form>"#,
                csrf = csrf_input(data.csrf),
                id = escape(&session.id)
            )
        };
        items.push_str(&format!(
            r#"<li data-session-id="{id}">
  <span><strong>{label}</strong><br><span class="muted">Started {created} · last active {seen}</span></span>
  {control}
</li>"#,
            id = escape(&session.id),
            label = escape(if session.label.is_empty() {
                "Unknown client"
            } else {
                &session.label
            }),
            created = format_utc(session.created_at),
            seen = format_utc(session.last_seen_at),
            control = control
        ));
    }
    if items.is_empty() {
        items.push_str(r#"<li><span class="muted">No active sessions.</span></li>"#);
    }
    format!(
        r#"<section class="card" data-sessions-card>
  <h2>Sessions</h2>
  <p class="muted">Every browser sign-in is a separate session. Revoking another session needs a recent confirmation.</p>
  <ul class="list" data-sessions>{items}</ul>
  <form method="POST" action="/web/sessions/revoke-others" class="inline">
    {csrf}
    <button type="submit" class="secondary">Sign out other sessions</button>
  </form>
  <form method="POST" action="/web/logout-all" class="inline">
    {csrf}
    <button type="submit" class="danger">Sign out everywhere</button>
  </form>
</section>"#,
        items = items,
        csrf = csrf_input(data.csrf)
    )
}

fn devices_card(data: &AccountPageData<'_>) -> String {
    let mut items = String::new();
    for device in data.devices {
        items.push_str(&format!(
            r#"<li data-device-id="{id}">
  <span><strong>{name}</strong><br><span class="muted">{kind} · added {when}</span></span>
  <form method="POST" action="/web/devices/remove" class="inline">
    {csrf}
    <input type="hidden" name="device_id" value="{id}">
    <button type="submit" class="secondary">Remove</button>
  </form>
</li>"#,
            id = escape(&device.device_id),
            name = escape(&device.name),
            kind = escape(&device.kind),
            when = format_utc(device.registered_at),
            csrf = csrf_input(data.csrf)
        ));
    }
    if items.is_empty() {
        items.push_str(r#"<li><span class="muted">No paired computers or phones yet.</span></li>"#);
    }
    format!(
        r#"<section class="card" data-devices-card>
  <h2>Household devices</h2>
  <p class="muted">These count against the household limit (3 computers, 5 phones). Removing one frees its slot; the device keeps local files and asks to pair again.</p>
  <ul class="list" data-devices>{items}</ul>
</section>"#,
        items = items
    )
}

fn token_card(data: &AccountPageData<'_>) -> String {
    let shown = data
        .account_token
        .map(|token| {
            format!(
                r#"<div class="warn" data-account-token>
  <strong>Copy this token now. It is shown once.</strong>
  <p><code>{}</code></p>
</div>"#,
                escape(token)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<section class="card" data-token-card>
  <h2>Desktop and daemon access token</h2>
  <p class="muted">The legacy bearer token links computers and the daemon to Relay + Sync. Rotating it needs a recent confirmation and replaces the old token immediately; linked computers must link again.</p>
  <form method="POST" action="/web/account-token/rotate" class="inline">
    {csrf}
    <button type="submit" class="secondary">Rotate token</button>
  </form>
  {shown}
</section>"#,
        csrf = csrf_input(data.csrf),
        shown = shown
    )
}

fn audit_card(data: &AccountPageData<'_>) -> String {
    let rows = if data.audit.is_empty() {
        r#"<tr><td colspan="4" class="muted">No security events yet.</td></tr>"#.to_string()
    } else {
        data.audit
            .iter()
            .take(25)
            .map(|event| {
                format!(
                    r#"<tr><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>"#,
                    format_utc(event.ts),
                    escape(&event.event),
                    escape(&event.outcome),
                    escape(event.detail.as_deref().unwrap_or(""))
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        r#"<section class="card" data-audit-card>
  <h2>Recent security activity</h2>
  <p class="muted">Sign-ins, session changes and sensitive actions for this account. Passwords, codes and tokens are never recorded.</p>
  <table class="table" data-audit>
    <thead><tr><th>Time</th><th>Event</th><th>Outcome</th><th>Detail</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
</section>"#,
        rows = rows
    )
}

fn delete_card(data: &AccountPageData<'_>) -> String {
    format!(
        r#"<section class="card" data-delete-card>
  <h2>Delete account</h2>
  <div class="warn">
    <p><strong>Deleting stops everything tied to this account.</strong> Plan access, sessions, paired devices and the encrypted Relay + Sync bundle are erased. If a subscription is active, cancel it first; this page does not cancel billing.</p>
    <p>Your files, chats, routines and assistant data on your computers stay. This cannot be undone.</p>
  </div>
  <form method="POST" action="/web/account/delete">
    {csrf}
    <label>Type your email address to confirm <input type="email" name="confirm" autocomplete="off" required></label>
    <label>Password <input type="password" name="password" autocomplete="current-password" required></label>
    {mfa}
    <button type="submit" class="danger">Delete account</button>
  </form>
</section>"#,
        csrf = csrf_input(data.csrf),
        mfa = mfa_fields(data.mfa_enabled)
    )
}
