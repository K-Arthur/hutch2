//! Server-rendered authentication pages: sign-up, sign-in, MFA challenge,
//! password reset, verification messages and shared layout. Pages never embed
//! bearer tokens, and password inputs are masked with autocomplete hints.

use crate::auth_pages_style::{error_html, escape, layout, notice_html};

pub fn signin_page(message: Option<&str>, error: Option<&str>) -> String {
    let body = format!(
        r#"<h1>Sign in</h1>
<p class="lead">Sign in to manage your Hutch account, plan and sessions.</p>
{notice}{error}
<form method="POST" action="/web/signin" data-signin-form>
  <label>Email <input type="email" name="email" autocomplete="username" required></label>
  <label>Password <input type="password" name="password" autocomplete="current-password" required></label>
  <button type="submit">Sign in</button>
</form>
<p class="muted"><a href="/forgot">Forgot your password?</a> · <a href="/signup">Create an account</a></p>
<details class="card">
  <summary>Didn't get the verification email?</summary>
  <form method="POST" action="/web/verify/resend">
    <label>Email <input type="email" name="email" autocomplete="email" required></label>
    <button type="submit" class="secondary">Resend verification email</button>
  </form>
</details>"#,
        notice = notice_html(message),
        error = error_html(error),
    );
    layout("Sign in", &body)
}

pub fn signup_page(error: Option<&str>, message: Option<&str>) -> String {
    let body = format!(
        r#"<h1>Create your Hutch account</h1>
<p class="lead">One account covers Relay + Sync and your household devices.</p>
{notice}{error}
<form method="POST" action="/web/signup" data-signup-form>
  <label>Email <input type="email" name="email" autocomplete="email" required></label>
  <label>Password <input type="password" name="password" autocomplete="new-password" minlength="12" maxlength="256" required></label>
  <p class="muted">At least 12 characters. Use a password manager; never reuse a password.</p>
  <button type="submit">Create account</button>
</form>
<p class="muted">Already have an account? <a href="/signin">Sign in</a></p>"#,
        notice = notice_html(message),
        error = error_html(error),
    );
    layout("Create account", &body)
}

pub fn forgot_page(message: Option<&str>, error: Option<&str>) -> String {
    let body = format!(
        r#"<h1>Reset your password</h1>
<p class="lead">We'll email a single-use link that expires in one hour. Signing in with a new password signs out every session.</p>
{notice}{error}
<form method="POST" action="/web/forgot">
  <label>Email <input type="email" name="email" autocomplete="email" required></label>
  <button type="submit">Send reset link</button>
</form>
<p class="muted"><a href="/signin">Back to sign in</a></p>"#,
        notice = notice_html(message),
        error = error_html(error),
    );
    layout("Reset password", &body)
}

pub fn reset_page(token: &str, error: Option<&str>) -> String {
    let body = format!(
        r#"<h1>Choose a new password</h1>
<p class="lead">The reset link works once. Every existing session is signed out when the password changes.</p>
{error}
<form method="POST" action="/web/reset" data-reset-form>
  <input type="hidden" name="token" value="{token}">
  <label>New password <input type="password" name="password" autocomplete="new-password" minlength="12" maxlength="256" required></label>
  <button type="submit">Set password</button>
</form>"#,
        error = error_html(error),
        token = escape(token)
    );
    layout("Reset password", &body)
}

pub fn mfa_page(error: Option<&str>, expired: bool) -> String {
    let body = if expired {
        r#"<h1>Two-step verification</h1>
<p class="warn" role="alert">This sign-in attempt expired. Start again from the sign-in page.</p>
<p><a class="primary-link" href="/signin">Go to sign in</a></p>"#
            .to_string()
    } else {
        format!(
            r#"<h1>Two-step verification</h1>
<p class="lead">Enter the 6-digit code from your authenticator app, or use one of your saved recovery codes if your device is lost.</p>
{error}
<form method="POST" action="/web/mfa" data-mfa-form>
  <label>Authenticator code <input type="text" name="code" inputmode="numeric" pattern="[0-9]{{6}}" maxlength="6" autocomplete="one-time-code" placeholder="123456"></label>
  <label>Or recovery code <input type="text" name="recovery_code" maxlength="32" autocomplete="off" placeholder="ABCD-EFGH-IJKL-MNOP"></label>
  <button type="submit">Verify and sign in</button>
</form>
<p class="muted">Each recovery code works once. <a href="/signin">Start over</a></p>"#,
            error = error_html(error)
        )
    };
    layout("Two-step verification", &body)
}

pub fn message_page(title: &str, message: &str) -> String {
    let body = format!(
        "<h1>{}</h1><p class=\"lead\">{}</p><p><a class=\"primary-link\" href=\"/signin\">Go to sign in</a></p>",
        escape(title),
        escape(message)
    );
    layout(title, &body)
}
