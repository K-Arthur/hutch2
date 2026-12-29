//! Session-based account page: identity status, plan and trial controls,
//! reauthentication, two-step verification enrollment, recovery codes and
//! one-time token displays. Security cards live in `auth_pages_security`.

use crate::auth::model::{AuthAudit, SessionSummary};
use crate::auth_pages_style::{error_html, escape, layout, notice_html};
use crate::plans;
use crate::store::Device;

pub struct AccountPageData<'a> {
    pub email: &'a str,
    pub verified: bool,
    pub pending_email: Option<&'a str>,
    pub entitlement_json: &'a str,
    pub csrf: &'a str,
    pub reauth_recent: bool,
    pub mfa_enabled: bool,
    pub recovery_remaining: usize,
    pub enrollment: Option<(&'a str, &'a str)>,
    pub recovery_codes: Option<&'a [String]>,
    pub account_token: Option<&'a str>,
    pub sessions: &'a [SessionSummary],
    pub devices: &'a [Device],
    pub audit: &'a [AuthAudit],
    pub notice: Option<&'a str>,
    pub error: Option<&'a str>,
}

pub fn account_page(data: &AccountPageData<'_>) -> String {
    let mut body = String::new();
    body.push_str(&header(data));
    body.push_str(&notice_html(data.notice));
    body.push_str(&error_html(data.error));
    body.push_str(&plan_card(data));
    body.push_str(&confirm_card(data));
    body.push_str(&mfa_card(data));
    body.push_str(&crate::auth_pages_security::security_cards(data));
    body.push_str(&signout_card(data));
    layout("Hutch account", &body)
}

fn csrf_input(csrf: &str) -> String {
    format!(
        r#"<input type="hidden" name="csrf_token" value="{}">"#,
        escape(csrf)
    )
}

pub(crate) fn mfa_fields(mfa_enabled: bool) -> &'static str {
    if !mfa_enabled {
        return "";
    }
    r#"<label>Authenticator code <input type="text" name="code" inputmode="numeric" pattern="[0-9]{6}" maxlength="6" autocomplete="one-time-code" placeholder="123456"></label>
  <label>Or recovery code <input type="text" name="recovery_code" maxlength="32" autocomplete="off" placeholder="ABCD-EFGH-IJKL-MNOP"></label>"#
}

fn header(data: &AccountPageData<'_>) -> String {
    let (class, word) = if data.verified {
        ("ok", "Verified")
    } else {
        ("warn", "Not verified")
    };
    let resend = if data.verified {
        String::new()
    } else {
        format!(
            r#"<form method="POST" action="/web/verify/resend" class="inline">
  <input type="hidden" name="email" value="{email}">
  <button type="submit" class="secondary">Resend verification email</button>
</form>"#,
            email = escape(data.email)
        )
    };
    let pending = data
        .pending_email
        .map(|address| {
            format!(
                r#"<p class="warn" role="status" data-pending-email>Waiting for confirmation at <strong>{}</strong>. Your current address stays active until you open the link.</p>"#,
                escape(address)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div data-account-page>
<h1>Your Hutch account</h1>
<div class="row">
  <span data-account-email>{email}</span>
  <span class="state {class}">{word}</span>
</div>
{pending}
{resend}"#,
        email = escape(data.email),
        class = class,
        word = word,
        pending = pending,
        resend = resend
    )
}

fn plan_card(data: &AccountPageData<'_>) -> String {
    let csrf = csrf_input(data.csrf);
    let plans_html = plans::plans()
        .into_iter()
        .map(|plan| {
            let label = if plan.id == "supporter_monthly" {
                format!("{} — ${} to ${} a month", plan.name, 3, 5)
            } else {
                format!("{} — {}", plan.name, plan.price_label)
            };
            format!(
                r#"<form method="POST" action="/web/checkout" class="inline">
  {csrf}
  <input type="hidden" name="plan" value="{id}">
  <button type="submit" class="secondary">{label}</button>
</form>"#,
                csrf = csrf,
                id = plan.id,
                label = escape(&label)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<section class="card" data-entitlement-card>
  <h2>Plan and trial</h2>
  <p class="muted" data-lapse-terms>{lapse}</p>
  <pre data-entitlement>{entitlement}</pre>
  <h3>Choose a plan</h3>
  {plans_html}
  <form method="POST" action="/web/trial" class="inline">
    {csrf}
    <button type="submit" class="secondary">Start the 30-day trial, no card</button>
  </form>
</section>"#,
        lapse = escape(plans::LAPSE_SENTENCE),
        entitlement = escape(data.entitlement_json),
        plans_html = plans_html,
        csrf = csrf
    )
}

fn confirm_card(data: &AccountPageData<'_>) -> String {
    let (class, word) = if data.reauth_recent {
        ("ok", "Recent confirmation")
    } else {
        ("warn", "Confirmation needed")
    };
    format!(
        r#"<section class="card" data-reauth-card>
  <div class="card-head"><h2>Confirm it's you</h2><span class="state {class}">{word}</span></div>
  <p class="muted">Sensitive actions need your password again, plus your authenticator code when two-step verification is on. Confirmation lasts 5 minutes.</p>
  <form method="POST" action="/web/reauth">
    {csrf}
    <label>Password <input type="password" name="password" autocomplete="current-password" required></label>
    {mfa}
    <button type="submit" class="secondary">Confirm</button>
  </form>
</section>"#,
        class = class,
        word = word,
        csrf = csrf_input(data.csrf),
        mfa = mfa_fields(data.mfa_enabled)
    )
}

fn mfa_card(data: &AccountPageData<'_>) -> String {
    let (class, word) = if data.mfa_enabled {
        ("ok", "On")
    } else {
        ("idle", "Off")
    };
    let recovery = if data.mfa_enabled {
        format!("{} recovery codes remaining.", data.recovery_remaining)
    } else {
        "Add a 6-digit code from your phone when you sign in.".to_string()
    };
    let mut body = format!(
        r#"<section class="card" data-mfa-card>
  <div class="card-head"><h2>Two-step verification</h2><span class="state {class}">{word}</span></div>
  <p class="muted">Use an authenticator app. {recovery}</p>"#,
        class = class,
        word = word,
        recovery = recovery
    );
    body.push_str(&mfa_controls(data));
    if let Some((secret, uri)) = data.enrollment {
        body.push_str(&mfa_enrollment_html(data.csrf, secret, uri));
    }
    if let Some(codes) = data.recovery_codes {
        body.push_str(&mfa_recovery_html(codes));
    }
    body.push_str("</section>");
    body
}

fn mfa_controls(data: &AccountPageData<'_>) -> String {
    let csrf = csrf_input(data.csrf);
    if data.mfa_enabled {
        return format!(
            r#"<form method="POST" action="/web/mfa/recovery-codes" class="inline">
  {csrf}
  <button type="submit" class="secondary">Generate new recovery codes</button>
</form>
<form method="POST" action="/web/mfa/disable" class="inline">
  {csrf}
  <button type="submit" class="danger">Turn off two-step verification</button>
</form>"#
        );
    }
    format!(
        r#"<form method="POST" action="/web/mfa/enroll" class="inline">
  {csrf}
  <button type="submit" class="secondary">Set up two-step verification</button>
</form>"#
    )
}

fn mfa_enrollment_html(csrf: &str, secret: &str, uri: &str) -> String {
    format!(
        r#"<div data-mfa-enrollment>
  <h3>Add this key to your authenticator app</h3>
  <p class="muted">Key: <code data-mfa-secret>{secret}</code></p>
  <p class="muted">Setup link: <code>{uri}</code></p>
  <form method="POST" action="/web/mfa/confirm">
    {csrf}
    <label>6-digit code from the app <input type="text" name="code" inputmode="numeric" pattern="[0-9]{{6}}" maxlength="6" autocomplete="one-time-code" required></label>
    <button type="submit">Turn on two-step verification</button>
  </form>
</div>"#,
        secret = escape(secret),
        uri = escape(uri),
        csrf = csrf_input(csrf)
    )
}

fn mfa_recovery_html(codes: &[String]) -> String {
    let items = codes
        .iter()
        .map(|code| format!("<li>{}</li>", escape(code)))
        .collect::<Vec<_>>()
        .join("");
    format!(
        r#"<div class="warn" data-recovery-codes>
  <strong>Save these recovery codes now. They are shown once and each works once.</strong>
  <ul class="codes">{items}</ul>
</div>"#,
        items = items
    )
}

fn signout_card(data: &AccountPageData<'_>) -> String {
    format!(
        r#"<section class="card">
  <form method="POST" action="/web/signout" class="inline">
    {csrf}
    <button type="submit" class="secondary">Sign out</button>
  </form>
</section>
</div>"#,
        csrf = csrf_input(data.csrf)
    )
}
