//! Session and MFA cookie parsing and attributes. Access cookies are
//! `HttpOnly`, `SameSite=Lax`, path `/`; refresh and MFA challenge cookies are
//! `HttpOnly`, `SameSite=Strict`, path `/`; all get `Secure` when the service
//! is configured for TLS termination.

use crate::http::Request;

pub const ACCESS_COOKIE: &str = "hutch_session";
pub const REFRESH_COOKIE: &str = "hutch_refresh";
pub const MFA_COOKIE: &str = "hutch_mfa";
pub const CSRF_HEADER: &str = "x-csrf-token";
pub const CSRF_FIELD: &str = "csrf_token";

pub fn cookie_value(request: &Request, name: &str) -> Option<String> {
    let header = request.header("cookie")?;
    header.split(';').find_map(|pair| {
        let (key, value) = pair.trim().split_once('=')?;
        if key.trim() == name {
            let value = value.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        } else {
            None
        }
    })
}

pub fn access_cookie(token: &str, max_age: u64, secure: bool) -> (String, String) {
    set_cookie(ACCESS_COOKIE, token, max_age, "/", "Lax", secure)
}

pub fn refresh_cookie(token: &str, max_age: u64, secure: bool) -> (String, String) {
    set_cookie(REFRESH_COOKIE, token, max_age, "/", "Strict", secure)
}

pub fn mfa_cookie(token: &str, max_age: u64, secure: bool) -> (String, String) {
    set_cookie(MFA_COOKIE, token, max_age, "/", "Strict", secure)
}

pub fn clear_access_cookie(secure: bool) -> (String, String) {
    set_cookie(ACCESS_COOKIE, "", 0, "/", "Lax", secure)
}

pub fn clear_refresh_cookie(secure: bool) -> (String, String) {
    set_cookie(REFRESH_COOKIE, "", 0, "/", "Strict", secure)
}

pub fn clear_mfa_cookie(secure: bool) -> (String, String) {
    set_cookie(MFA_COOKIE, "", 0, "/", "Strict", secure)
}

fn set_cookie(
    name: &str,
    value: &str,
    max_age: u64,
    path: &str,
    same_site: &str,
    secure: bool,
) -> (String, String) {
    let mut text =
        format!("{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; SameSite={same_site}");
    if max_age == 0 {
        text.push_str("; Expires=Thu, 01 Jan 1970 00:00:00 GMT");
    }
    if secure {
        text.push_str("; Secure");
    }
    ("Set-Cookie".to_string(), text)
}
