//! Parsing a raw binary GET response from the loopback daemon channel.

use serde_json::Value;

use crate::channel::Problem;

pub(crate) fn parse_response(response: &[u8]) -> Result<(String, Vec<u8>), Problem> {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP body"))?;
    let head = String::from_utf8_lossy(&response[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP status"))?;
    let body = &response[split + 4..];
    if status >= 400 {
        let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        return Err(crate::channel::problem_from_body(status, &value));
    }
    let content_type = head
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-type")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default();
    Ok((content_type, body.to_vec()))
}
