//! curl subprocess transport for HTTPS requests.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;

use super::http::{HttpRequest, HttpResponse};

pub(super) fn curl_send(request: &HttpRequest) -> Result<HttpResponse, String> {
    let config = curl_config(request);
    let child = spawn_curl(&config, &[])?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        return Err(curl_error(&output.stderr));
    }
    parse_curl_output(&output.stdout)
}

pub(super) fn curl_send_stream(
    request: &HttpRequest,
    on_event: &mut dyn FnMut(Option<u16>, &[u8]),
) -> Result<HttpResponse, String> {
    let config = curl_request_config(request);
    let mut child = spawn_curl(&config, &["--no-buffer", "--include"])?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "curl produced no stdout".to_string())?;
    let stderr = child.stderr.take();
    let stderr_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    });
    let head = super::http_stream::read_head(&mut stdout)?;
    on_event(Some(head.status), &[]);
    let body = super::http_stream::stream_body(&mut stdout, head.leftover, false, on_event)?;
    drop(stdout);
    let status = child
        .wait()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    let stderr = stderr_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(curl_error(&stderr));
    }
    Ok(HttpResponse {
        status: head.status,
        body,
    })
}

fn spawn_curl(config: &str, extra_args: &[&str]) -> Result<std::process::Child, String> {
    let mut command = Command::new("curl");
    command
        .args(extra_args)
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    Ok(child)
}

fn curl_error(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    format!(
        "curl failed: {}",
        text.lines().next().unwrap_or("unknown error")
    )
}

fn curl_config(request: &HttpRequest) -> String {
    let mut config = curl_request_config(request);
    config.push_str("write-out = \"\\n%{http_code}\"\n");
    config
}

fn curl_request_config(request: &HttpRequest) -> String {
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
