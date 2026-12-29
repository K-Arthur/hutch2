//! Server-rendered web pages for sign-up, sign-in, password reset, email
//! verification and the session-based account page. Pages never embed account
//! bearer tokens and password inputs are masked.

pub fn signin_page(message: Option<&str>, error: Option<&str>) -> String {
    let notice = notice_html(message);
    let error = error_html(error);
    let body = format!(
        r#"<h1>Sign in</h1>
{notice}{error}
<form method="POST" action="/web/signin" data-signin-form>
  <label>Email <input type="email" name="email" autocomplete="username" required></label>
  <label>Password <input type="password" name="password" autocomplete="current-password" required></label>
  <button type="submit">Sign in</button>
</form>
<p class="muted"><a href="/forgot">Forgot your password?</a> · <a href="/signup">Create an account</a></p>"#
    );
    layout("Sign in", &body)
}

pub fn signup_page(error: Option<&str>, message: Option<&str>) -> String {
    let notice = notice_html(message);
    let error = error_html(error);
    let body = format!(
        r#"<h1>Create your Hutch account</h1>
{notice}{error}
<form method="POST" action="/web/signup" data-signup-form>
  <label>Email <input type="email" name="email" autocomplete="email" required></label>
  <label>Password <input type="password" name="password" autocomplete="new-password" minlength="12" required></label>
  <p class="muted">At least 12 characters. Use a password manager; never reuse a password.</p>
  <button type="submit">Create account</button>
</form>
<p class="muted">Already have an account? <a href="/signin">Sign in</a></p>"#
    );
    layout("Create account", &body)
}

pub fn forgot_page(message: Option<&str>, error: Option<&str>) -> String {
    let notice = notice_html(message);
    let error = error_html(error);
    let body = format!(
        r#"<h1>Reset your password</h1>
{notice}{error}
<form method="POST" action="/web/forgot">
  <label>Email <input type="email" name="email" autocomplete="email" required></label>
  <button type="submit">Send reset link</button>
</form>
<p class="muted"><a href="/signin">Back to sign in</a></p>"#
    );
    layout("Reset password", &body)
}

pub fn reset_page(token: &str, error: Option<&str>) -> String {
    let error = error_html(error);
    let body = format!(
        r#"<h1>Choose a new password</h1>
{error}
<form method="POST" action="/web/reset" data-reset-form>
  <input type="hidden" name="token" value="{token}">
  <label>New password <input type="password" name="password" autocomplete="new-password" minlength="12" required></label>
  <button type="submit">Set password</button>
</form>"#,
        token = escape(token)
    );
    layout_with_headers("Reset password", &body, true)
}

pub fn message_page(title: &str, message: &str) -> String {
    let body = format!(
        "<h1>{}</h1><p>{}</p><p><a href=\"/signin\">Go to sign in</a></p>",
        escape(title),
        escape(message)
    );
    layout(title, &body)
}

pub fn account_page(
    email: &str,
    entitlement_json: &str,
    csrf_token: &str,
    verified: bool,
    forms_html: &str,
) -> String {
    let verify_notice = if verified {
        ""
    } else {
        r#"<p class="warn" data-email-unverified>This email address is not verified yet.</p>"#
    };
    let body = format!(
        r#"<h1>Your Hutch account</h1>
<p data-account-email>{email}</p>
{verify_notice}
<p data-lapse-terms>{lapse}</p>
<pre data-entitlement>{entitlement}</pre>
<h2>Choose a plan</h2>
{forms}
<form method="POST" action="/web/signout">
  <input type="hidden" name="csrf_token" value="{csrf}">
  <button type="submit">Sign out</button>
</form>"#,
        email = escape(email),
        lapse = escape(crate::plans::LAPSE_SENTENCE),
        entitlement = escape(entitlement_json),
        forms = forms_html,
        csrf = escape(csrf_token)
    );
    layout("Hutch account", &body)
}

fn layout(title: &str, body: &str) -> String {
    layout_with_headers(title, body, false)
}

fn layout_with_headers(title: &str, body: &str, no_referrer: bool) -> String {
    let referrer = if no_referrer {
        "<meta name=\"referrer\" content=\"no-referrer\">"
    } else {
        ""
    };
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
{referrer}
<title>Hutch — {title}</title>
<style>
:root {{ color-scheme: dark; --bg:#09090b; --panel:#101013; --line:rgba(255,255,255,.09); --text:#ededf0; --muted:#a3a3ae; --primary:#34d399; --ink:#052e21; --warn:#fbbf24; }}
* {{ box-sizing: border-box; }}
body {{ margin:0; background:var(--bg); color:var(--text); font:15px/1.5 system-ui, sans-serif; }}
main {{ max-width: 560px; margin: 0 auto; padding: 40px 24px 64px; }}
h1 {{ font-size: 26px; margin: 0 0 12px; }}
form {{ display:grid; gap:10px; margin: 18px 0; }}
label {{ display:grid; gap:6px; font-size:13px; color:var(--muted); }}
input {{ background:#060608; color:var(--text); border:1px solid var(--line); border-radius:8px; padding:10px 12px; }}
button {{ background:var(--primary); color:var(--ink); border:0; border-radius:8px; padding:10px 14px; font-weight:600; cursor:pointer; }}
.muted {{ color: var(--muted); font-size:13px; }}
.error {{ border:1px solid rgba(251,113,133,.5); background:rgba(251,113,133,.08); padding:10px 12px; border-radius:8px; }}
.notice {{ border:1px solid rgba(52,211,153,.4); background:rgba(52,211,153,.08); padding:10px 12px; border-radius:8px; }}
.warn {{ border:1px solid rgba(251,191,36,.4); background:rgba(251,191,36,.08); padding:10px 12px; border-radius:8px; }}
a {{ color: var(--primary); }}
pre {{ white-space: pre-wrap; background:var(--panel); border:1px solid var(--line); border-radius:8px; padding:12px; }}
</style>
</head>
<body><main>{body}</main></body>
</html>"#,
        title = escape(title),
        referrer = referrer,
        body = body
    )
}

fn notice_html(message: Option<&str>) -> String {
    message
        .map(|text| format!("<p class=\"notice\">{}</p>", escape(text)))
        .unwrap_or_default()
}

fn error_html(error: Option<&str>) -> String {
    error
        .map(|text| format!("<p class=\"error\" role=\"alert\">{}</p>", escape(text)))
        .unwrap_or_default()
}

pub fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
