//! URL parsing for the daemon HTTP transport.

#[derive(Clone, Debug)]
pub(super) struct Url {
    pub(super) scheme: String,
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) path: String,
}

impl Url {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        let (scheme, rest) = value
            .split_once("://")
            .ok_or_else(|| format!("url {value} has no scheme"))?;
        let scheme = scheme.to_ascii_lowercase();
        let (authority, raw_path) = match rest.find(['/', '?']) {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, ""),
        };
        let (host, port) = split_authority(authority, &scheme)?;
        if host.is_empty() {
            return Err(format!("url {value} has no host"));
        }
        Ok(Self {
            scheme,
            host,
            port,
            path: if raw_path.is_empty() {
                "/".to_string()
            } else if raw_path.starts_with('?') {
                format!("/{raw_path}")
            } else {
                raw_path.to_string()
            },
        })
    }

    pub(super) fn host_header(&self) -> String {
        let default = match self.scheme.as_str() {
            "https" => 443,
            _ => 80,
        };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

fn split_authority(authority: &str, scheme: &str) -> Result<(String, u16), String> {
    let default = if scheme == "https" { 443 } else { 80 };
    if let Some(rest) = authority.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = match tail.strip_prefix(':') {
            Some(port) => port
                .parse()
                .map_err(|_| format!("invalid port in {authority}"))?,
            None => default,
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.chars().all(|value| value.is_ascii_digit()) =>
        {
            Ok((
                host.to_string(),
                port.parse()
                    .map_err(|_| format!("invalid port in {authority}"))?,
            ))
        }
        _ => Ok((authority.to_string(), default)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls_with_defaults_and_paths() {
        let url = Url::parse("http://127.0.0.1:8080/v1/models").expect("url");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, 8080);
        assert_eq!(url.path, "/v1/models");
        let url = Url::parse("https://openrouter.ai").expect("url");
        assert_eq!(url.port, 443);
        assert_eq!(url.host_header(), "openrouter.ai");
        let url = Url::parse("http://127.0.0.1:8080?x=1").expect("url");
        assert_eq!(url.host_header(), "127.0.0.1:8080");
        assert_eq!(url.path, "/?x=1");
    }
}
