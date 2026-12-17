//! Refusal rules shared by the Rust bridge and mirrored in native code.
//!
//! The device key signs only the canonical `hutch-approval-v1` message and
//! only with fields shaped exactly as S3.2's daemon expects. Credential slots
//! are bounded names and values are bounded opaque strings. Every helper
//! rejects malformed input before any native call, so the plugin has no
//! arbitrary-blob signing or unbounded storage path.

/// The fixed first line of a canonical phone approval message.
pub const APPROVAL_PREFIX: &str = "hutch-approval-v1";

/// Parsed canonical approval fields, in message order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalFields {
    pub approval_id: String,
    pub decision: String,
    pub device_id: String,
    pub timestamp: String,
    pub nonce: String,
}

/// Validate one approval id (1 to 128 ASCII alphanumeric, hyphen or underscore).
pub fn validate_approval_id(value: &str) -> Result<(), String> {
    bounded_identifier(value, 1, 128).map_err(|_| "the approval id is malformed".to_string())
}

/// Accept only the decisions the daemon accepts from the phone.
///
/// The lock-screen notification still offers only approve_once and deny; the
/// in-app approval sheet also uses approve_class when the daemon offers it.
pub fn validate_decision(value: &str) -> Result<(), String> {
    if matches!(value, "approve_once" | "approve_class" | "deny") {
        Ok(())
    } else {
        Err("the phone decision is not one of approve_once, approve_class or deny".to_string())
    }
}

/// Validate one paired device id (1 to 80 identifier characters).
pub fn validate_device_id(value: &str) -> Result<(), String> {
    bounded_identifier(value, 1, 80).map_err(|_| "the device id is malformed".to_string())
}

/// Validate a millisecond timestamp as 1 to 20 ASCII digits.
pub fn validate_timestamp(value: &str) -> Result<(), String> {
    let digits =
        !value.is_empty() && value.len() <= 20 && value.bytes().all(|byte| byte.is_ascii_digit());
    if digits {
        Ok(())
    } else {
        Err("the timestamp is malformed".to_string())
    }
}

/// Validate a decision nonce as 16 to 128 identifier characters.
pub fn validate_nonce(value: &str) -> Result<(), String> {
    bounded_identifier(value, 16, 128).map_err(|_| "the decision nonce is malformed".to_string())
}

/// Validate all approval fields and build the exact canonical message.
pub fn canonical_approval_message(fields: &ApprovalFields) -> Result<String, String> {
    validate_approval_id(&fields.approval_id)?;
    validate_decision(&fields.decision)?;
    validate_device_id(&fields.device_id)?;
    validate_timestamp(&fields.timestamp)?;
    validate_nonce(&fields.nonce)?;
    Ok(format!(
        "{APPROVAL_PREFIX}\n{}\n{}\n{}\n{}\n{}",
        fields.approval_id, fields.decision, fields.device_id, fields.timestamp, fields.nonce
    ))
}

/// Parse a canonical message into fields, refusing any extra line or shape.
pub fn parse_canonical_message(message: &str) -> Result<ApprovalFields, String> {
    let mut lines = message.split('\n');
    if lines.next() != Some(APPROVAL_PREFIX) {
        return Err("the message is not a canonical approval".to_string());
    }
    let fields: Vec<&str> = lines.collect();
    if fields.len() != 5 {
        return Err("the message has the wrong shape".to_string());
    }
    let parsed = ApprovalFields {
        approval_id: fields[0].to_string(),
        decision: fields[1].to_string(),
        device_id: fields[2].to_string(),
        timestamp: fields[3].to_string(),
        nonce: fields[4].to_string(),
    };
    canonical_approval_message(&parsed)?;
    Ok(parsed)
}

/// Validate a credential slot name: 1 to 64 lowercase identifier characters.
pub fn validate_slot(value: &str) -> Result<(), String> {
    let valid = !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        });
    if valid {
        Ok(())
    } else {
        Err("the credential slot is malformed".to_string())
    }
}

/// Validate a credential value as non-empty UTF-8 up to 4096 bytes with no NUL.
pub fn validate_credential_value(value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 4096 || value.contains('\0') {
        return Err("the credential value is malformed".to_string());
    }
    Ok(())
}

fn bounded_identifier(value: &str, min: usize, max: usize) -> Result<(), ()> {
    if value.len() < min || value.len() > max {
        return Err(());
    }
    let valid = value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if valid { Ok(()) } else { Err(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> ApprovalFields {
        ApprovalFields {
            approval_id: "hutch-approval-1".to_string(),
            decision: "approve_once".to_string(),
            device_id: "dev-abc".to_string(),
            timestamp: "1797485542839".to_string(),
            nonce: "0123456789abcdef0123456789abcdef".to_string(),
        }
    }

    #[test]
    fn canonical_message_matches_the_daemon_format() {
        let message = canonical_approval_message(&fields()).expect("canonical");
        assert_eq!(
            message,
            "hutch-approval-v1\nhutch-approval-1\napprove_once\ndev-abc\n1797485542839\n0123456789abcdef0123456789abcdef"
        );
        assert_eq!(parse_canonical_message(&message).expect("parsed"), fields());
    }

    #[test]
    fn unshaped_messages_are_refused() {
        for message in [
            "sign this please",
            "hutch-approval-v1\nonly\nfive\nfields",
            "hutch-approval-v1\nhutch-approval-1\napprove_once\ndev-abc\n1797485542839\nnonce\n",
            "hutch-approval-v1\nhutch-approval-1\ndeny\ndev-abc\nnot-a-number\n0123456789abcdef",
            "hutch-approval-v1\nhutch-approval-1\ndeny\ndev-abc\n1797485542839\nshort",
            "hutch-approval-v1\nbad id\napprove_once\ndev-abc\n1797485542839\n0123456789abcdef",
        ] {
            assert!(parse_canonical_message(message).is_err(), "{message:?}");
        }
    }

    #[test]
    fn approval_field_edges_are_strict() {
        assert!(validate_decision("approve_once").is_ok());
        assert!(validate_decision("approve_class").is_ok());
        assert!(validate_decision("deny").is_ok());
        assert!(validate_decision("approve_always").is_err());
        assert!(validate_decision("deny\n").is_err());
        assert!(validate_approval_id("").is_err());
        assert!(validate_approval_id(&"a".repeat(128)).is_ok());
        assert!(validate_approval_id(&"a".repeat(129)).is_err());
        assert!(validate_device_id(&"a".repeat(80)).is_ok());
        assert!(validate_device_id(&"a".repeat(81)).is_err());
        assert!(validate_timestamp("0").is_ok());
        assert!(validate_timestamp("").is_err());
        assert!(validate_timestamp("12a").is_err());
        assert!(validate_nonce(&"n".repeat(16)).is_ok());
        assert!(validate_nonce(&"n".repeat(15)).is_err());
        assert!(validate_nonce(&"n".repeat(129)).is_err());
    }

    #[test]
    fn credential_slots_and_values_are_bounded() {
        assert!(validate_slot("channel_token").is_ok());
        assert!(validate_slot("relay-key_2").is_ok());
        assert!(validate_slot("").is_err());
        assert!(validate_slot("Upper").is_err());
        assert!(validate_slot("has space").is_err());
        assert!(validate_slot(&"s".repeat(65)).is_err());
        assert!(validate_credential_value("token").is_ok());
        assert!(validate_credential_value("").is_err());
        assert!(validate_credential_value(&"x".repeat(4096)).is_ok());
        assert!(validate_credential_value(&"x".repeat(4097)).is_err());
        assert!(validate_credential_value("has\0nul").is_err());
    }
}
