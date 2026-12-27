//! MCP protocol version negotiation. Hutch offers the newest revision it
//! implements and accepts the server's answer only if it is one Hutch can
//! speak; anything else ends the connection instead of guessing. The
//! stateless 2026-07-28 revision is not implemented.

use crate::json::Json;

pub const OFFERED: &str = "2025-11-25";

pub const ACCEPTED: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The version the server chose in its `initialize` result.
pub fn negotiated(result: &Json) -> Result<String, String> {
    let version = result
        .get("protocolVersion")
        .and_then(Json::as_str)
        .ok_or_else(|| "the server's initialize reply has no protocolVersion".to_string())?;
    if ACCEPTED.contains(&version) {
        Ok(version.to_string())
    } else {
        Err(format!(
            "the server speaks MCP {version}; Hutch speaks {}",
            ACCEPTED.join(", ")
        ))
    }
}

/// Streamable HTTP sends `MCP-Protocol-Version` after initialize from
/// 2025-06-18 on.
pub fn wants_header(version: &str) -> bool {
    version >= "2025-06-18"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn accepts_known_versions_and_refuses_others() {
        let reply = |v: &str| json::parse(&format!(r#"{{"protocolVersion":"{v}"}}"#)).unwrap();
        assert_eq!(negotiated(&reply("2024-11-05")).unwrap(), "2024-11-05");
        assert_eq!(negotiated(&reply("2025-11-25")).unwrap(), "2025-11-25");
        assert!(negotiated(&reply("2026-07-28")).is_err());
        assert!(negotiated(&json::parse("{}").unwrap()).is_err());
        assert!(wants_header("2025-11-25") && !wants_header("2025-03-26"));
    }
}
