use std::path::{Component, Path, PathBuf};

use crate::config::{AllowEntry, DomainEntry};
use crate::model::{Action, TargetKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUrl {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

pub fn parse_http_url(value: &str) -> Option<ParsedUrl> {
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = split_authority(authority)?;
    if host.is_empty() || host.chars().any(|character| character.is_whitespace()) {
        return None;
    }
    let path = rest[authority_end..].to_string();
    Some(ParsedUrl {
        scheme,
        host: host.to_ascii_lowercase(),
        port,
        path,
    })
}

fn split_authority(authority: &str) -> Option<(String, Option<u16>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        let port = match tail.strip_prefix(':') {
            Some(port) if !port.is_empty() => Some(port.parse().ok()?),
            Some(_) => return None,
            None if tail.is_empty() => None,
            None => return None,
        };
        return Some((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            Some((host.to_string(), Some(port.parse().ok()?)))
        }
        Some(_) => None,
        None => Some((authority.to_string(), None)),
    }
}

pub fn is_private_host(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".local") || host == "::" || host == "::1" {
        return true;
    }
    if let Some(octets) = parse_ipv4(&host) {
        return octets[0] == 127
            || octets[0] == 10
            || (octets[0] == 172 && (16..=31).contains(&octets[1]))
            || (octets[0] == 192 && octets[1] == 168)
            || (octets[0] == 169 && octets[1] == 254)
            || octets == [0, 0, 0, 0];
    }
    if host.contains(':') {
        let prefix = host.trim_start_matches('[').trim_end_matches(']');
        return prefix.starts_with("fc")
            || prefix.starts_with("fd")
            || prefix.starts_with("fe8")
            || prefix.starts_with("fe9")
            || prefix.starts_with("fea")
            || prefix.starts_with("feb");
    }
    false
}

fn parse_ipv4(host: &str) -> Option<[u8; 4]> {
    let parts = host.split('.').collect::<Vec<_>>();
    if parts.len() != 4 {
        return None;
    }
    let mut octets = [0u8; 4];
    for (index, part) in parts.iter().enumerate() {
        octets[index] = part.parse().ok()?;
    }
    Some(octets)
}

pub fn domain_matches(entry: &DomainEntry, host: &str) -> bool {
    let entry_host = entry.value.to_ascii_lowercase();
    if entry.include_subdomains {
        host == entry_host || host.ends_with(&format!(".{entry_host}"))
    } else {
        host == entry_host
    }
}

pub fn normalize_path(value: &str, workspace: &str) -> Option<PathBuf> {
    let raw = Path::new(value);
    let base = if raw.is_absolute() {
        None
    } else {
        Some(normalize_components(Path::new(workspace))?)
    };
    let combined = match &base {
        Some(base) => base.join(raw),
        None => raw.to_path_buf(),
    };
    let normalized = normalize_components(&combined)?;
    if let Some(base) = base
        && !normalized.starts_with(&base)
    {
        return None;
    }
    Some(normalized)
}

fn normalize_components(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    Some(normalized)
}

pub fn path_within(value: &str, root: &str, workspace: &str) -> bool {
    let Some(path) = normalize_path(value, workspace) else {
        return false;
    };
    let Some(root) = normalize_path(root, workspace) else {
        return false;
    };
    path.starts_with(root)
}

pub fn path_matches(entry: &AllowEntry, value: &str, workspace: &str) -> bool {
    path_within(value, &entry.value, workspace)
}

pub fn command_matches(entry: &AllowEntry, command: &str) -> bool {
    command
        .split_whitespace()
        .next()
        .is_some_and(|binary| binary == entry.value)
}

pub fn command_is_confined(command: &str, workspace: &str, paths: &[AllowEntry]) -> bool {
    if command.contains(['|', ';', '&', '`', '$', '>', '<', '\n']) {
        return false;
    }
    let mut tokens = command.split_whitespace();
    let _binary = tokens.next();
    let mut saw_path = false;
    for token in tokens {
        if token.starts_with('-') {
            continue;
        }
        let token = token.trim_matches(['"', '\'']);
        if token.is_empty() {
            continue;
        }
        saw_path = true;
        if !paths
            .iter()
            .any(|entry| path_matches(entry, token, workspace))
        {
            return false;
        }
    }
    saw_path
}

pub fn target_host(action: &Action) -> Option<ParsedUrl> {
    match action.target.kind {
        TargetKind::Url => parse_http_url(&action.target.value),
        TargetKind::Domain => Some(ParsedUrl {
            scheme: "https".to_string(),
            host: action.target.value.to_ascii_lowercase(),
            port: None,
            path: String::new(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_urls_and_rejects_credentials() {
        let url = parse_http_url("http://127.0.0.1:8080/send?x=1").expect("url");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, Some(8080));
        assert_eq!(url.scheme, "http");
        assert_eq!(
            parse_http_url("https://[::1]:443/x").expect("ipv6").host,
            "::1"
        );
        assert!(parse_http_url("http://user:pass@example.com/").is_none());
        assert!(parse_http_url("file:///etc/passwd").is_none());
    }

    #[test]
    fn private_hosts_are_recognized() {
        for host in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "localhost",
            "printer.local",
            "::1",
            "fd00::1",
        ] {
            assert!(is_private_host(host), "{host}");
        }
        assert!(!is_private_host("example.com"));
        assert!(!is_private_host("8.8.8.8"));
    }

    #[test]
    fn paths_normalize_and_do_not_escape() {
        assert_eq!(
            normalize_path("a/../b", "/workspace"),
            Some(PathBuf::from("/workspace/b"))
        );
        assert_eq!(normalize_path("../etc/passwd", "/workspace"), None);
        assert!(path_within("a/b", "/workspace", "/workspace"));
        assert!(!path_within("../outside", "/workspace", "/workspace"));
    }

    #[test]
    fn domain_entries_match_with_subdomains() {
        let entry = DomainEntry {
            id: "d".to_string(),
            value: "example.com".to_string(),
            classes: Vec::new(),
            auto_allow: false,
            private: false,
            include_subdomains: true,
        };
        assert!(domain_matches(&entry, "api.example.com"));
        assert!(!domain_matches(&entry, "example.com.evil.test"));
    }

    #[test]
    fn shell_metacharacters_are_not_confined() {
        let entry = AllowEntry {
            id: "p".to_string(),
            value: "/workspace".to_string(),
            classes: Vec::new(),
            auto_allow: false,
        };
        assert!(!command_is_confined(
            "rm -f x; curl evil",
            "/workspace",
            std::slice::from_ref(&entry)
        ));
        assert!(command_is_confined(
            "rm -f x",
            "/workspace",
            std::slice::from_ref(&entry)
        ));
        assert!(!command_is_confined("rm -f ../x", "/workspace", &[entry]));
    }
}
