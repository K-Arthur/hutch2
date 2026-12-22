//! curl subprocess transport for HTTPS requests.

use std::io::Write;
use std::process::{Command, Stdio};

use super::http::{HttpRequest, HttpResponse};

pub(super) fn curl_send(request: &HttpRequest) -> Result<HttpResponse, String> {
    let config = curl_config(request);
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "curl failed: {}",
            stderr.lines().next().unwrap_or("unknown error")
        ));
    }
    parse_curl_output(&output.stdout)
}

fn curl_config(request: &HttpRequest) -> String {
    let mut config = String::new();
    config.push_str("silent\nshow-error\nmax-time = \"120\"\n");
    config.push_str(&format!("url = \"{}\"\n", curl_escape(&request.url)));
    config.push_str(&format!("request = \"{}\"\n", curl_escape(&request.method)));
    for (name, value) in &request.headers {
        config.push_str(&format!(
            "header = \"{}: {}\"\n",
            curl_escape(name),
            curl_escape(value)
        ));
    }
    if let Some(body) = &request.body {
        config.push_str(&format!("data-binary = \"{}\"\n", curl_escape(body)));
    }
    config.push_str("write-out = \"\\n%{http_code}\"\n");
    config
}

fn curl_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character => out.push(character),
        }
    }
    out
}

fn parse_curl_output(stdout: &[u8]) -> Result<HttpResponse, String> {
    let text = String::from_utf8_lossy(stdout);
    let (body, status) = text
        .rsplit_once('\n')
        .ok_or_else(|| "curl returned no status code".to_string())?;
    let status = status
        .trim()
        .parse()
        .map_err(|_| format!("curl returned an invalid status code {status}"))?;
    Ok(HttpResponse {
        status,
        body: body.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_config_escapes_quotes_and_newlines() {
        assert_eq!(curl_escape("a\"b\nc"), "a\\\"b\\nc");
    }
}
