//! Heuristics for credentials that would leak if they sat in a command line
//! or a config literal: argv is readable by every local user through the
//! process list, and config files are not the credential store. A hit is a
//! refusal, and the fix is always the same: move the value to `env_refs` or
//! `header_refs` so it is resolved from the credential store at start.

const PREFIXES: &[&str] = &[
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "npm_",
    "pypi-",
    "hf_",
    "Bearer ",
    "Basic ",
];

const FLAG_WORDS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "api-key",
    "api_key",
    "authorization",
    "credential",
];

const FLAG_SAFE: &[&str] = &["file", "path", "env", "dir", "ref"];

/// True when `value` has the shape of a credential.
pub fn looks_like_secret(value: &str) -> bool {
    let value = value.trim();
    if PREFIXES
        .iter()
        .any(|prefix| value.starts_with(prefix) && value.len() >= prefix.len() + 8)
    {
        return true;
    }
    if is_jwt(value) {
        return true;
    }
    let tokenish = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    tokenish
        && value.len() >= 32
        && value.chars().any(|c| c.is_ascii_uppercase())
        && value.chars().any(|c| c.is_ascii_lowercase())
        && value.chars().any(|c| c.is_ascii_digit())
}

fn is_jwt(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && value.starts_with("eyJ")
        && parts.iter().all(|part| {
            part.len() >= 4
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '='))
        })
}

/// True when a command-line flag names a credential (`--api-key`,
/// `--token=…`), so the value after it is one.
pub fn is_secret_flag(flag: &str) -> bool {
    let name = flag.trim_start_matches('-').to_ascii_lowercase();
    if !flag.starts_with('-') || name.is_empty() {
        return false;
    }
    FLAG_WORDS.iter().any(|word| name.contains(word))
        && !FLAG_SAFE.iter().any(|word| name.contains(word))
}

/// Indexes of arguments that carry a credential.
pub fn secret_args(args: &[String]) -> Vec<usize> {
    let mut hits = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if arg.starts_with('-') => (flag, Some(value)),
            _ => (arg.as_str(), None),
        };
        let after_flag = index > 0 && is_secret_flag(&args[index - 1]) && !arg.starts_with('-');
        let inline_secret = inline.is_some_and(|value| is_secret_flag(flag) && !value.is_empty());
        if after_flag || inline_secret || looks_like_secret(arg) {
            hits.push(index);
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn finds_credentials_in_arguments() {
        let list = args(&[
            "-y",
            "@modelcontextprotocol/server-github@1.2.0",
            "--token",
            "abc",
            "--api-key=xyz",
            "--api-key-file",
            "/home/me/key",
            "ghp_0123456789abcdefghij",
        ]);
        assert_eq!(secret_args(&list), vec![3, 4, 7]);
    }

    #[test]
    fn leaves_ordinary_values_alone() {
        for value in [
            "/usr/local/bin/server",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "--port",
            "8080",
            "skip-this",
            "my-server-name",
        ] {
            assert!(!looks_like_secret(value), "{value}");
        }
        assert!(looks_like_secret("sk-ant-0123456789abcdef"));
        assert!(looks_like_secret("eyJhbGciOiJI.eyJzdWIiOiIx.c2lnbmF0dXJl"));
        assert!(looks_like_secret("Abcdefghijklmnopqrstuvwxyz0123456789"));
    }
}
