//! The environment a local MCP server starts with. The daemon's own
//! environment can hold provider keys and tokens, so a server gets only the
//! variables a program needs to find itself, its locale, temp space and the
//! network, then what its config names. Credentials reach it only through
//! `env_refs`, resolved from the credential store at start.

use std::collections::BTreeMap;

/// Variables passed through from the daemon. Names only; nothing here is a
/// credential by convention. Proxy URLs are the operator's own settings and
/// are passed so package launchers keep working behind a proxy.
pub const PASSED: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "TZ",
    "TERM",
    "TMPDIR",
    "TEMP",
    "TMP",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];

/// The passed-through part of the environment, read from the daemon now.
pub fn base_env() -> BTreeMap<String, String> {
    PASSED
        .iter()
        .filter_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| ((*name).to_string(), value))
        })
        .collect()
}
